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

    private static void Click(IntPtr window, int x, int y)
    {
        Rect bounds;
        Require(GetClientRect(window, out bounds), "Could not measure the dashboard");
        double scale = bounds.right / 436.0;
        int px = (int)Math.Round(x * scale), py = (int)Math.Round(y * scale);
        var point = new IntPtr(px | (py << 16));
        Send(window, 0x201, new IntPtr(1), point);
        Send(window, 0x202, IntPtr.Zero, point);
    }

    private static void EditField(IntPtr window, int x, int y, string text, int key)
    {
        Click(window, x, y);
        IntPtr edit = FindWindowEx(window, IntPtr.Zero, "EDIT", null);
        Require(edit != IntPtr.Zero, "Expected the dashboard's native edit control");
        Require(SendMessage(edit, 0x000C, IntPtr.Zero, text) != IntPtr.Zero, "Could not edit the field");
        Require(PostMessage(edit, 0x100, new IntPtr(key), new IntPtr(1)), "Could not post the modal key");
        var wait = Stopwatch.StartNew();
        while (FindWindowEx(window, IntPtr.Zero, "EDIT", null) != IntPtr.Zero && wait.ElapsedMilliseconds < 2000)
            Thread.Sleep(10);
        Require(FindWindowEx(window, IntPtr.Zero, "EDIT", null) == IntPtr.Zero, "Modal remained open after Enter or Escape");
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
        Click(window, 108, 345);
        Require(Enabled("auto_attack") && !Enabled("auto_wall_upgrades"), "Auto Attack altered wall settings");
        Click(window, 108, 393);
        Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
        Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
        string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
        Require(Regex.IsMatch(config, "\"attack_type\"\\s*:\\s*\"around_the_base\""),
                "Attack type picker did not save Around the Base");
        Click(window, 305, 345);
        Require(Enabled("auto_attack") && Enabled("auto_wall_upgrades"), "Could not combine the two options");
        Click(window, 108, 345);
        Require(!Enabled("auto_attack") && Enabled("auto_wall_upgrades"), "Auto Walls depended on Auto Attack");
        EditField(window, 376, 393, "85", 0x0D);
        EditField(window, 376, 393, "9", 0x1B);
        Require(Threshold("wall_storage_percent") == 85, "Storage threshold edit did not persist");
        using (Capture(window, Path.Combine(output, "walls-only.png"))) { }
        Click(window, 90, 417);
        using (var active = Capture(window, Path.Combine(output, "walls-started.png")))
        {
            double scale = active.Width / 436.0;
            Color primary = active.GetPixel((int)(45 * scale), (int)(418 * scale));
            Color stop = active.GetPixel((int)(314 * scale), (int)(418 * scale));
            Require(primary.G > primary.R + 50 && stop.G < stop.R + 50,
                    "Walls-only Start did not expose the session's Pause and Stop controls");
        }
        Click(window, 343, 416);
    }

    private static void CheckThresholdBar(IntPtr window, string property, int labelY, int barY)
    {
        // Exact entry supports values above the slider's range.
        EditField(window, 370, labelY, "2500000", 0x0D);
        Require(Threshold(property) == 2500000, "Exact entry unexpectedly capped " + property);
        Click(window, 405, barY);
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
        for (int y = 0; y < first.Height; y += 6)
            for (int x = 0; x < first.Width; x += 6)
                if (first.GetPixel(x, y) != second.GetPixel(x, y)) changed++;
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
                    Click(window, 290, 152);
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    string config = File.ReadAllText(Environment.GetEnvironmentVariable("COC_CONFIG_PATH"));
                    Require(config.Contains("\"" + gameTitle + "\""), "First-run picker did not save the selected game");
                    Thread.Sleep(300);
                    using (var home = Capture(window, Path.Combine(output, "selected-home.png")))
                    {
                        Require(ChangedSamples(initial, home) > 120, "Choosing the game did not open Home");
                        SwitchTabByKeyboard(window, 1);
                        Thread.Sleep(300);
                        using (var shortcut = Capture(window, Path.Combine(output, "home-shortcut.png")))
                            Require(ChangedSamples(home, shortcut) < 100, "First-run picker did not navigate to Home");
                        SwitchTabByKeyboard(window, 3);
                        Thread.Sleep(300);
                        using (var stats = Capture(window, Path.Combine(output, "statistics.png")))
                            Require(ChangedSamples(home, stats) > 120, "Statistics shortcut did not open the statistics panel");
                    }
                    SwitchTabByKeyboard(window, 2);
                    Thread.Sleep(300);
                    using (Capture(window, Path.Combine(output, "settings.png"))) { }
                    Click(window, 330, 238);
                    Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    EditField(window, 355, 502, "7.5", 0x0D);
                    EditField(window, 355, 373, "250", 0x0D);
                    Require(Threshold("attack_click_delay_ms") == 250, "Attack click delay did not persist from Settings");
                    EditField(window, 355, 416, "321", 0x0D);
                    EditField(window, 355, 416, "912", 0x1B);
                    SwitchTabByKeyboard(window, 1);
                    Thread.Sleep(300);
                    using (Capture(window, Path.Combine(output, "home.png"))) { }
                    Click(window, 330, 150);
                    Send(window, 0x100, new IntPtr(0x28), new IntPtr(1));
                    Send(window, 0x100, new IntPtr(0x0D), new IntPtr(1));
                    long previousGold = Threshold("min_gold");
                    EditField(window, 370, 250, "10000", 0x1B);
                    Require(Threshold("min_gold") == previousGold, "Escape committed a threshold edit");
                    CheckThresholdBar(window, "min_gold", 250, 269);
                    CheckThresholdBar(window, "min_elixir", 293, 313);
                    CheckHomeAutomation(window, output);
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
