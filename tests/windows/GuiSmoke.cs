using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

public static class HarvesterGuiSmoke
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct Startup
    {
        public int size;
        public string reserved, desktop, title;
        public uint x, y, width, height, columns, rows, attributes, flags;
        public ushort show, reservedBytes;
        public IntPtr reservedData, stdin, stdout, stderr;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessInfo
    {
        public IntPtr process, thread;
        public uint pid, tid;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfo
    {
        public int size, width, height;
        public ushort planes, depth;
        public uint compression, bytes;
        public int pixelsPerMeterX, pixelsPerMeterY;
        public uint colors, important, firstColor;
    }

    private delegate bool WindowCallback(IntPtr window, IntPtr context);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateDesktop(string name, string device, IntPtr mode, uint flags, uint access, IntPtr security);
    [DllImport("user32")] private static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32", SetLastError = true)] private static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32")] private static extern bool EnumDesktopWindows(IntPtr desktop, WindowCallback cb, IntPtr context);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder buffer, int length);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder buffer, int length);
    [DllImport("user32")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateWindowEx(uint exStyle, string cls, string title, uint style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);
    [DllImport("user32")] private static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32")] private static extern bool GetLayeredWindowAttributes(IntPtr window, out uint color, out byte alpha, out uint flags);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32")] private static extern bool GetClientRect(IntPtr window, out Rect size);
    [DllImport("user32", SetLastError = true)] private static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32")] private static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("gdi32")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32")] private static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapInfo info, uint usage, out IntPtr bits, IntPtr section, uint offset);
    [DllImport("gdi32")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
    [DllImport("gdi32")] private static extern bool GdiFlush();
    [DllImport("gdi32")] private static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32")] private static extern bool DeleteDC(IntPtr dc);
    [DllImport("user32")] private static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr SendMessageTimeout(IntPtr window, uint msg, IntPtr wparam, IntPtr lparam, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint msg, IntPtr wparam, string text);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern bool PostMessage(IntPtr window, uint msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32")] private static extern bool GetKeyboardState(byte[] state);
    [DllImport("user32")] private static extern bool SetKeyboardState(byte[] state);
    [DllImport("user32")] private static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32")] private static extern uint GetCurrentThreadId();
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern bool CreateProcess(string image, StringBuilder command, IntPtr processAttributes, IntPtr threadAttributes, bool inherit, uint flags, IntPtr environment, string directory, ref Startup startup, out ProcessInfo process);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateJobObject(IntPtr attributes, string name);
    [DllImport("kernel32", SetLastError = true)] private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32")] private static extern bool TerminateJobObject(IntPtr job, uint exitCode);
    [DllImport("kernel32")] private static extern bool TerminateProcess(IntPtr process, uint exitCode);
    [DllImport("kernel32")] private static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32")] private static extern uint WaitForSingleObject(IntPtr handle, uint timeout);
    [DllImport("kernel32")] private static extern bool GetExitCodeProcess(IntPtr handle, out uint exitCode);
    [DllImport("kernel32")] private static extern bool CloseHandle(IntPtr handle);
    [DllImport("shell32", CharSet = CharSet.Unicode)] private static extern uint ExtractIconEx(string file, int index, IntPtr large, IntPtr small, uint count);

    private static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }

    private static void Send(IntPtr window, uint message, IntPtr wparam, IntPtr lparam)
    {
        IntPtr result;
        if (SendMessageTimeout(window, message, wparam, lparam, 2, 3000, out result) == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error(), "GUI did not respond to message " + message);
    }

    // The redesigned client is 436 x 584 logical pixels, scaled to the work area.
    private static IntPtr PointAt(IntPtr window, int x, int y)
    {
        Rect bounds;
        Require(GetClientRect(window, out bounds), "Could not measure the dashboard");
        int px = (int)Math.Round(x * bounds.right / 436.0), py = (int)Math.Round(y * bounds.bottom / 584.0);
        return new IntPtr(px | (py << 16));
    }

    private static void Click(IntPtr window, int x, int y)
    {
        var point = PointAt(window, x, y);
        Send(window, 0x201, new IntPtr(1), point);
        Send(window, 0x202, IntPtr.Zero, point);
    }

    private static Color Sample(Bitmap image, int x, int y)
    {
        return image.GetPixel((int)(x * image.Width / 436.0), (int)(y * image.Height / 584.0));
    }

    private static void ExpectColor(Bitmap image, int x, int y, int rgb, string control)
    {
        Color actual = Sample(image, x, y);
        Color expected = Color.FromArgb(rgb);
        const int tolerance = 14;
        Require(Math.Abs(actual.R - expected.R) <= tolerance && Math.Abs(actual.G - expected.G) <= tolerance &&
                Math.Abs(actual.B - expected.B) <= tolerance,
                String.Format("{0} at ({1}, {2}) expected #{3:X6}, got #{4:X6}", control, x, y, rgb, actual.ToArgb() & 0xffffff));
    }

    private static IntPtr BeginEdit(IntPtr window, int x, int y, string text)
    {
        Click(window, x, y);
        IntPtr edit = FindWindowEx(window, IntPtr.Zero, "EDIT", null);
        Require(edit != IntPtr.Zero, String.Format("No editor opened at ({0}, {1})", x, y));
        Require(SendMessage(edit, 0x000C, IntPtr.Zero, text) != IntPtr.Zero, "Could not edit the field");
        return edit;
    }

    private static void WaitForEditorExit()
    {
        // The EDIT child is destroyed immediately. The outgoing panel still
        // blocks clicks for 130 ms, plus time for the next Windows paint.
        Thread.Sleep(200);
    }

    private static void EditField(IntPtr window, int x, int y, string text, int key, string screenshot = null)
    {
        IntPtr edit = BeginEdit(window, x, y, text);
        if (screenshot != null)
        {
            Thread.Sleep(200);
            using (Capture(window, screenshot)) { }
        }
        Require(PostMessage(edit, 0x100, new IntPtr(key), new IntPtr(1)), "Could not post the modal key");
        var wait = Stopwatch.StartNew();
        while (FindWindowEx(window, IntPtr.Zero, "EDIT", null) != IntPtr.Zero && wait.ElapsedMilliseconds < 2000)
            Thread.Sleep(10);
        Require(FindWindowEx(window, IntPtr.Zero, "EDIT", null) == IntPtr.Zero, "Modal remained open after Enter or Escape");
        WaitForEditorExit();
    }

    private static void CheckAmountEditor(IntPtr window, string output)
    {
        long gold = Threshold("min_gold");
        IntPtr edit = BeginEdit(window, 370, 333, "-100");
        Thread.Sleep(200);
        using (var invalid = Capture(window, Path.Combine(output, "amount-invalid.png")))
            ExpectColor(invalid, 290, 484, 0x374450, "Disabled Save");
        Click(window, 338, 484);
        Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
        Require(FindWindowEx(window, IntPtr.Zero, "EDIT", null) == edit && Threshold("min_gold") == gold,
                "An invalid amount closed the editor or changed the threshold");
        Require(SendMessage(edit, 0x000C, IntPtr.Zero, "1,250,000") != IntPtr.Zero, "Could not correct the amount");
        using (var valid = Capture(window, Path.Combine(output, "amount-valid.png")))
            ExpectColor(valid, 290, 484, 0x52e7d1, "Enabled Save");
        Click(window, 338, 484);
        Require(FindWindowEx(window, IntPtr.Zero, "EDIT", null) == IntPtr.Zero && Threshold("min_gold") == 1250000,
                "Clicking Save did not commit the corrected amount");
        WaitForEditorExit();
    }

    private static void CheckPartialTracks(IntPtr window, string output)
    {
        EditField(window, 370, 387, "1,000,000", 0x0D, Path.Combine(output, "elixir-editor.png"));
        Require(Threshold("min_elixir") == 1000000, "The elixir field did not save the entered amount");
        // Exercise drag cancellation on the actual window before taking the reference-sized sample.
        Send(window, 0x201, new IntPtr(1), PointAt(window, 268, 359));
        Send(window, 0x200, new IntPtr(1), PointAt(window, 350, 359));
        Send(window, 0x1F, IntPtr.Zero, IntPtr.Zero); // WM_CANCELMODE
        Send(window, 0x202, IntPtr.Zero, PointAt(window, 350, 359));
        Require(Threshold("min_gold") == 1250000, "A cancelled drag committed a preview");
        Thread.Sleep(200);
        using (var partial = Capture(window, Path.Combine(output, "partial-tracks.png")))
        {
            ExpectColor(partial, 48, 359, 0xdb982c, "Gold track");
            ExpectColor(partial, 48, 413, 0xbb5b99, "Elixir track");
            ExpectColor(partial, 268, 359, 0xffd36e, "Restored gold thumb");
            ExpectColor(partial, 218, 413, 0xff85c7, "Elixir thumb");
            ExpectColor(partial, 340, 359, 0x505d70, "Inactive gold track");
            ExpectColor(partial, 340, 413, 0x505d70, "Inactive elixir track");
        }
    }

    private static void SwitchTabByKeyboard(IntPtr window, int number)
    {
        int pid;
        uint target = GetWindowThreadProcessId(window, out pid), current = GetCurrentThreadId();
        Require(AttachThreadInput(current, target, true), "Could not join the private GUI input queue");
        var saved = new byte[256];
        try
        {
            Require(GetKeyboardState(saved), "Could not read test keyboard state");
            var held = (byte[])saved.Clone();
            held[0x11] = held[0xA2] = 0x80;
            Require(SetKeyboardState(held), "Could not set Ctrl in the private input queue");
            Send(window, 0x100, new IntPtr(0x30 + number), new IntPtr(1));
        }
        finally { SetKeyboardState(saved); AttachThreadInput(current, target, false); }
    }

    private static long Threshold(string property)
    {
        string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
        var match = Regex.Match(config, "\"" + property + "\"\\s*:\\s*(-?\\d+)");
        Require(match.Success, "Threshold missing from saved configuration: " + property);
        return long.Parse(match.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture);
    }

    private static bool Enabled(string property)
    {
        string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
        var value = Regex.Match(config, "\"" + property + "\"\\s*:\\s*(true|false)");
        Require(value.Success, "Missing dashboard option " + property);
        return value.Groups[1].Value == "true";
    }

    private static void CheckHomeAutomation(IntPtr window, string output)
    {
        Require(!Enabled("auto_attack") && !Enabled("auto_wall_upgrades") && Threshold("wall_storage_percent") == 90,
                "New automation features must be opted into separately");
        Click(window, 108, 456);
        Require(Enabled("auto_attack") && !Enabled("auto_wall_upgrades"), "Auto Attack altered wall settings");
        Click(window, 108, 499);
        Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
        Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
        string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
        Require(Regex.IsMatch(config, "\"attack_type\"\\s*:\\s*\"around_the_base\""),
                "Attack type picker did not save Around the Base");
        Click(window, 305, 456);
        Require(Enabled("auto_attack") && Enabled("auto_wall_upgrades"), "Could not combine the two options");
        Click(window, 108, 456);
        Require(!Enabled("auto_attack") && Enabled("auto_wall_upgrades"), "Auto Walls depended on Auto Attack");
        // With Auto Attack off, the wall trigger moves to the first column.
        EditField(window, 160, 499, "85", 0x0D, Path.Combine(output, "wall-editor.png"));
        EditField(window, 160, 499, "9", 0x1B);
        Require(Threshold("wall_storage_percent") == 85, "Storage threshold edit did not persist");
        Thread.Sleep(200);
        using (Capture(window, Path.Combine(output, "walls-only.png"))) { }
        // Keep the fixture on this private desktop. Hidden mode uses Windows virtual desktops.
        Require(Enabled("stay_visible"), "Expected visible mode for the private fixture");
        Click(window, 90, 545);
        // Stop is revealed as Start contracts over 220 ms.
        Thread.Sleep(260);
        using (var active = Capture(window, Path.Combine(output, "walls-started.png")))
        {
            // Pause can be anywhere between pressed and released during this capture.
            Color pause = Sample(active, 45, 545);
            Require(pause.G > 180 && pause.B > 155 && pause.R < 110, "The session's Pause button is missing");
            ExpectColor(active, 294, 545, 0x252d3a, "Stop");
        }
        Click(window, 343, 545);
        // The fixture is stopped before we change the search mode or close the dashboard.
        var wait = Stopwatch.StartNew();
        while (true)
        {
            Thread.Sleep(100);
            using (var stopped = Capture(window, Path.Combine(output, "walls-stopped.png")))
            {
                Color start = Sample(stopped, 390, 545);
                if (start.G > 200 && start.B > 180 && start.R < 110) break;
            }
            Require(wait.ElapsedMilliseconds < 10000, "Stop did not return to the full-width Start button");
        }
    }

    private static void CheckThresholdBar(IntPtr window, string property, int labelY, int barY)
    {
        // Exact entry supports values above the slider's range.
        EditField(window, 370, labelY, "2500000", 0x0D);
        Require(Threshold(property) == 2500000, "Exact entry unexpectedly capped " + property);
        Click(window, 420, barY);
        Require(Threshold(property) == 2000000, "Pointer did not select the bar maximum for " + property);

        // Reach this slider in ordinary Tab order; preserve the other bar while looking for it.
        for (int i = 0; i < 24; i++)
        {
            Send(window, 0x100, new IntPtr(0x09), new IntPtr(1));
            Send(window, 0x100, new IntPtr(0x24), new IntPtr(1));
            if (Threshold(property) == 0) break;
            Send(window, 0x100, new IntPtr(0x23), new IntPtr(1));
        }
        Require(Threshold(property) == 0, "Home did not reach zero for " + property);
        Send(window, 0x100, new IntPtr(0x25), new IntPtr(1));
        Require(Threshold(property) == 0, "Left arrow crossed the minimum for " + property);
        Send(window, 0x100, new IntPtr(0x27), new IntPtr(1));
        Require(Threshold(property) == 10000, "Right arrow did not advance " + property);
        Send(window, 0x100, new IntPtr(0x23), new IntPtr(1));
        Send(window, 0x100, new IntPtr(0x27), new IntPtr(1));
        Require(Threshold(property) == 2000000, "End and right arrow exceeded the limit for " + property);
        Send(window, 0x100, new IntPtr(0x25), new IntPtr(1));
        Require(Threshold(property) == 1990000, "Left arrow did not decrement " + property);
        Send(window, 0x100, new IntPtr(0x23), new IntPtr(1));
    }

    private static void WaitForFade(IntPtr window)
    {
        uint color, flags;
        byte alpha;
        var limit = Stopwatch.StartNew();
        while (GetLayeredWindowAttributes(window, out color, out alpha, out flags) && alpha < 255)
        {
            Require(limit.ElapsedMilliseconds < 3000, "Dashboard stayed transparent after launch");
            Thread.Sleep(10);
        }
    }

    private static int ChangedSamples(Bitmap first, Bitmap second)
    {
        int changed = 0;
        for (int y = 0; y < 584; y += 6)
            for (int x = 0; x < 436; x += 6)
                if (Sample(first, x, y) != Sample(second, x, y)) changed++;
        return changed;
    }

    private static Bitmap Capture(IntPtr window, string path)
    {
        Rect bounds;
        Require(GetClientRect(window, out bounds) && bounds.right > 100 && bounds.bottom > 100,
                "GUI has no visible client area");
        var header = new BitmapInfo { size=40, width=bounds.right, height=-bounds.bottom, planes=1, depth=32 };
        IntPtr screen = GetDC(window), memory = CreateCompatibleDC(screen), bits;
        IntPtr dib = CreateDIBSection(screen, ref header, 0, out bits, IntPtr.Zero, 0);
        IntPtr old = SelectObject(memory, dib);
        Bitmap image;
        try
        {
            Require(screen != IntPtr.Zero && memory != IntPtr.Zero && bits != IntPtr.Zero && old != IntPtr.Zero,
                    "Windows could not allocate the private capture surface");
            Require(PrintWindow(window, memory, 3), "Windows could not capture the dashboard client area");
            GdiFlush();
            using (var pixels = new Bitmap(bounds.right, bounds.bottom, bounds.right * 4, PixelFormat.Format32bppRgb, bits))
                image = pixels.Clone(new Rectangle(0, 0, bounds.right, bounds.bottom), PixelFormat.Format24bppRgb);
        }
        finally
        {
            if (old != IntPtr.Zero) SelectObject(memory, old);
            if (dib != IntPtr.Zero) DeleteObject(dib);
            if (memory != IntPtr.Zero) DeleteDC(memory);
            if (screen != IntPtr.Zero) ReleaseDC(window, screen);
        }
        try
        {
            var colors = new HashSet<int>();
            for (int y = 0; y < image.Height; y += 5)
                for (int x = 0; x < image.Width; x += 5) colors.Add(image.GetPixel(x, y).ToArgb());
            image.Save(path, ImageFormat.Png);
            Require(colors.Count >= 20, "GUI returned an incomplete frame (" + colors.Count + " sampled colors): " + path);
            return image;
        }
        catch { image.Dispose(); throw; }
    }

    private static IntPtr FindWindow(IntPtr desktop, string exe, out int owner)
    {
        var limit = Stopwatch.StartNew();
        var name = new StringBuilder(128);
        int matchedPid = 0;
        IntPtr found = IntPtr.Zero;
        while (limit.Elapsed.TotalSeconds < 15 && found == IntPtr.Zero)
        {
            EnumDesktopWindows(desktop, delegate(IntPtr window, IntPtr ignored) {
                if (!IsWindowVisible(window)) return true;
                GetClassName(window, name, name.Capacity);
                if (name.ToString() != "HarvesterUI") return true;
                GetWindowText(window, name, name.Capacity);
                if (name.ToString() != "Harvester") return true;
                int pid;
                GetWindowThreadProcessId(window, out pid);
                using (var app = Process.GetProcessById(pid))
                {
                    if (!String.Equals(app.MainModule.FileName, exe, StringComparison.OrdinalIgnoreCase)) return true;
                }
                found = window;
                matchedPid = pid;
                return false;
            }, IntPtr.Zero);
            if (found == IntPtr.Zero) Thread.Sleep(40);
        }
        Require(found != IntPtr.Zero, "The expected dashboard window did not open on its private test desktop");
        owner = matchedPid;
        return found;
    }

    public static int[] Run(string exe, string output)
    {
        uint icons = ExtractIconEx(exe, -1, IntPtr.Zero, IntPtr.Zero, 0);
        Require(icons != 0 && icons != UInt32.MaxValue, "Executable has no embedded application icon");
        string name = "HarvesterTest" + Guid.NewGuid().ToString("N");
        IntPtr desktop = CreateDesktop(name, null, IntPtr.Zero, 0, 0xF01FF, IntPtr.Zero);
        if (desktop == IntPtr.Zero) throw new Win32Exception();
        IntPtr job = CreateJobObject(IntPtr.Zero, null);
        try
        {
            if (job == IntPtr.Zero) throw new Win32Exception();
            int[] measurements = null;
            Exception failure = null;
            var worker = new Thread(delegate() {
                try
                {
                    if (!SetThreadDesktop(desktop)) throw new Win32Exception();
                    measurements = Exercise(exe, output, name, desktop, job);
                }
                catch (Exception error) { failure = error; }
            });
            worker.IsBackground = true;
            worker.Start();
            if (!worker.Join(40000))
            {
                TerminateJobObject(job, 1);
                worker.Join(3000);
                throw new TimeoutException("The isolated dashboard did not finish the GUI checks");
            }
            if (failure != null) throw new InvalidOperationException(failure.Message, failure);
            return measurements;
        }
        finally
        {
            if (job != IntPtr.Zero) { TerminateJobObject(job, 1); CloseHandle(job); }
            CloseDesktop(desktop);
        }
    }

    private static int[] Exercise(string exe, string output, string name, IntPtr desktop, IntPtr job)
    {
        IntPtr oldDpi = SetThreadDpiAwarenessContext(new IntPtr(-4));
        var process = new ProcessInfo();
        const string gameTitle = "Clash game fixture";
        IntPtr game = IntPtr.Zero;
        try
        {
            game = CreateWindowEx(0, "STATIC", gameTitle, 0x10CF0000, 10, 10, 400, 300,
                                  IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (game == IntPtr.Zero) throw new Win32Exception();
            var startup = new Startup { size = Marshal.SizeOf(typeof(Startup)), desktop = "winsta0\\" + name };
            var args = new StringBuilder("\"" + exe + "\"");
            if (!CreateProcess(exe, args, IntPtr.Zero, IntPtr.Zero, false, 0x08000004,
                               IntPtr.Zero, output, ref startup, out process))
                throw new Win32Exception();
            if (!AssignProcessToJobObject(job, process.process))
            {
                int error = Marshal.GetLastWin32Error();
                TerminateProcess(process.process, 1);
                throw new Win32Exception(error, "Could not isolate the GUI test process");
            }
            Require(ResumeThread(process.thread) != UInt32.MaxValue, "Could not resume the GUI process");
            int owner;
            IntPtr window = FindWindow(desktop, exe, out owner);
            using (var app = Process.GetProcessById(owner))
            {
                IntPtr child = app.Handle;
                uint dpi = GetDpiForWindow(window);
                Require(dpi > 0, "GUI did not report a valid DPI");
                WaitForFade(window);
                using (var initial = Capture(window, Path.Combine(output, "first-run.png")))
                {
                    Require(Math.Abs(initial.Height - initial.Width * 584.0 / 436.0) < 2,
                            "Unexpected dashboard aspect ratio");
                    ExpectColor(initial, 290, 225, 0x52e7d1, "First-run window picker");
                    Click(window, 290, 225);
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
                    Require(config.Contains("\"" + gameTitle + "\""), "First-run picker did not save the selected game");
                    Thread.Sleep(300);
                    using (var home = Capture(window, Path.Combine(output, "selected-home.png")))
                    {
                        Require(ChangedSamples(initial, home) > 120, "Choosing the game did not open Home");
                        ExpectColor(home, 60, 86, 0x52e7d1, "Home tab indicator");
                        SwitchTabByKeyboard(window, 1);
                        Thread.Sleep(300);
                        using (var shortcut = Capture(window, Path.Combine(output, "home-shortcut.png")))
                            Require(ChangedSamples(home, shortcut) < 100, "First-run picker did not navigate to Home");
                        SwitchTabByKeyboard(window, 3);
                        Thread.Sleep(300);
                        using (var stats = Capture(window, Path.Combine(output, "statistics.png")))
                        {
                            Require(ChangedSamples(home, stats) > 120, "Statistics shortcut did not open the statistics panel");
                            ExpectColor(stats, 260, 86, 0x52e7d1, "Statistics tab indicator");
                        }
                        SwitchTabByKeyboard(window, 4);
                        Thread.Sleep(300);
                        using (var activity = Capture(window, Path.Combine(output, "activity.png")))
                            ExpectColor(activity, 365, 86, 0x52e7d1, "Activity tab indicator");
                    }
                    SwitchTabByKeyboard(window, 2);
                    Thread.Sleep(300);
                    using (var settings = Capture(window, Path.Combine(output, "settings.png")))
                        ExpectColor(settings, 155, 86, 0x52e7d1, "Settings tab indicator");
                    Click(window, 240, 250);
                    Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    EditField(window, 355, 541, "7.5", 0x0D, Path.Combine(output, "settings-editor.png"));
                    EditField(window, 355, 497, "2.5", 0x0D);
                    EditField(window, 355, 409, "250", 0x0D);
                    Require(Threshold("attack_click_delay_ms") == 250, "Attack click delay did not persist from Settings");
                    EditField(window, 355, 453, "321", 0x0D);
                    EditField(window, 355, 453, "912", 0x1B);
                    SwitchTabByKeyboard(window, 1);
                    Thread.Sleep(300);
                    using (var home = Capture(window, Path.Combine(output, "home.png")))
                    {
                        ExpectColor(home, 48, 529, 0x65edd6, "Start gradient top");
                        ExpectColor(home, 48, 561, 0x45dbc5, "Start gradient bottom");
                    }
                    Send(window, 0x201, new IntPtr(1), PointAt(window, 90, 545));
                    using (var pressed = Capture(window, Path.Combine(output, "start-pressed.png")))
                        ExpectColor(pressed, 48, 529, 0x35cbb4, "Pressed Start");
                    Send(window, 0x202, IntPtr.Zero, PointAt(window, 90, 510));
                    Click(window, 336, 291);
                    Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    CheckAmountEditor(window, output);
                    CheckPartialTracks(window, output);
                    long previousGold = Threshold("min_gold");
                    EditField(window, 370, 333, "10000", 0x1B);
                    Require(Threshold("min_gold") == previousGold, "Escape committed a threshold edit");
                    CheckThresholdBar(window, "min_gold", 333, 359);
                    CheckThresholdBar(window, "min_elixir", 387, 413);
                    CheckHomeAutomation(window, output);
                    Click(window, 108, 291);
                    Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    Send(window, 0x10, IntPtr.Zero, IntPtr.Zero);
                    uint exit;
                    uint wait = WaitForSingleObject(child, 10000);
                    Require(GetExitCodeProcess(child, out exit), "Could not read GUI process exit status");
                    Require(wait == 0 && exit == 0, String.Format("GUI close wait=0x{0:X8} exit=0x{1:X8}", wait, exit));
                    return new [] { initial.Width, initial.Height, (int)dpi, owner };
                }
            }
        }
        finally
        {
            if (game != IntPtr.Zero) DestroyWindow(game);
            if (process.thread != IntPtr.Zero) CloseHandle(process.thread);
            if (process.process != IntPtr.Zero) CloseHandle(process.process);
            if (oldDpi != IntPtr.Zero) SetThreadDpiAwarenessContext(oldDpi);
        }
    }
}
