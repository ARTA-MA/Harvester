param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [Parameter(Mandatory=$true)][string]$OutputDirectory,
    [string]$ConfigTemplate
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -eq 'Core') {
    # Use the inbox .NET Framework drawing assembly and compiler on every supported Windows host.
    $windowsPowerShell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $parameters = @('-NoLogo','-NoProfile','-ExecutionPolicy','Bypass','-File',$PSCommandPath,'-Executable',$Executable,'-OutputDirectory',$OutputDirectory)
    if ($ConfigTemplate) { $parameters += @('-ConfigTemplate',$ConfigTemplate) }
    & $windowsPowerShell @parameters
    if ($LASTEXITCODE -ne 0) { throw 'Dashboard verification failed in Windows PowerShell' }
    return
}
$root = Split-Path -Parent $PSScriptRoot
if (-not $ConfigTemplate) { $ConfigTemplate = Join-Path $root 'config.example.json' }
$exe = (Resolve-Path -LiteralPath $Executable).Path
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
New-Item -ItemType Directory -Path $out -ErrorAction Stop | Out-Null
$config = Join-Path $out 'isolated-config.json'
$settings = Get-Content -Raw -LiteralPath $ConfigTemplate | ConvertFrom-Json
$settings.stay_visible = $true
$settings.window_title = ''
$settings.ocr_backend = 'auto'
$settings.instant_replay = $false
$settings.require = 'either'
[IO.File]::WriteAllText($config, ($settings | ConvertTo-Json -Depth 8), [Text.UTF8Encoding]::new($false))

# A GUI-subsystem executable opens directly from Explorer without a console window.
$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
try {
    $reader.BaseStream.Position = 0x3C
    $pe = $reader.ReadInt32()
    $reader.BaseStream.Position = $pe
    if ($reader.ReadUInt32() -ne 0x4550) { throw 'Invalid Windows executable' }
    $reader.BaseStream.Position = $pe + 4 + 20 + 68
    if ($reader.ReadUInt16() -ne 2) { throw 'Expected a Windows GUI-subsystem executable' }
} finally { $reader.Dispose() }

if (-not ('HarvesterGuiSmoke' -as [type])) {
    Add-Type -Path (Join-Path $root 'tests/windows/GuiSmoke.cs') -ReferencedAssemblies 'System.Drawing.dll'
}
$previousConfig = $env:COC_CONFIG_PATH
try {
    $env:COC_CONFIG_PATH = $config
    $size = [HarvesterGuiSmoke]::Run($exe, $out)
    $after = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
    if ($after.stay_visible -ne $false -or $after.require -cne 'both') {
        throw 'The Home search mode or match rule did not persist to the isolated config'
    }
    if ($after.window_title -cne 'Clash game fixture' -or $after.ocr_backend -cne 'cpu' -or $after.panel_timeout -ne 7.5 -or $after.stable_timeout -ne 2.5) {
        throw 'Game selection, OCR backend or timeout settings did not persist'
    }
    if ($after.max_skips -ne 321 -or $after.min_gold -ne 2000000 -or $after.min_elixir -ne 2000000) { throw 'Numeric settings did not persist correctly' }
    if ($after.auto_attack -ne $false -or $after.auto_wall_upgrades -ne $true -or $after.wall_storage_percent -ne 85 -or $after.attack_type -cne 'around_the_base') { throw 'Home automation choices did not persist correctly' }
    $entry = 'executable with no arguments'
    $result = [ordered]@{
        passed=$true; executable=$exe; executable_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
        entry_point=$entry; windows_subsystem='GUI'; window_class='HarvesterUI'; window_title='Harvester'
        client_width=$size[0]; client_height=$size[1]; dpi=$size[2]; process_id=$size[3]
        home=(Join-Path $out 'home.png'); settings=(Join-Path $out 'settings.png'); statistics=(Join-Path $out 'statistics.png')
        activity=(Join-Path $out 'activity.png'); settings_editor=(Join-Path $out 'settings-editor.png')
        partial_tracks=(Join-Path $out 'partial-tracks.png'); pressed_start=(Join-Path $out 'start-pressed.png')
        invalid_amount=(Join-Path $out 'amount-invalid.png'); valid_amount=(Join-Path $out 'amount-valid.png')
        button_and_track_colors_verified=$true; invalid_save_blocked=$true; cancelled_drag_restored=$true
        first_run_game_chosen=$true; guided_to_home=$true; panel_timeout_seconds=$after.panel_timeout; ocr_backend=$after.ocr_backend
        stable_timeout_seconds=$after.stable_timeout; match_rule=$after.require; all_four_tab_shortcuts=$true
        visibility_toggled=$true; enter_saved_max_skips=$true; escape_preserved_values=$true; ctrl_1_home=$true
        threshold_bar_maximum=2000000; exact_entry_above_bar_verified=$true
        independent_home_automation_options=$true; attack_type=$after.attack_type; wall_storage_percent=$after.wall_storage_percent; walls_start_after_window_selection=$true
        stop_returned_to_idle=$true; clean_close=$true; isolated_config=$config; private_desktop=$true
    }
    $result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $out 'result.json') -Encoding UTF8
    Write-Host "GUI passed via $entry. Screenshots: $out"
} finally {
    [Environment]::SetEnvironmentVariable('COC_CONFIG_PATH', $previousConfig, 'Process')
}
