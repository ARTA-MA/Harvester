param([Parameter(Mandatory=$true)][string]$Package, [switch]$Gpu, [string]$ExpectedLabels)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$priorFixtures = $env:HARVESTER_TEST_FIXTURES
# The test process runs from an empty directory. Resolve a private corpus here,
# while keeping the independent comparison labels pinned to the checkout.
$fixtures = if ($priorFixtures) {
    (Resolve-Path -LiteralPath $priorFixtures).ProviderPath
} else {
    Join-Path $root 'tests/fixtures'
}
$Package = (Resolve-Path -LiteralPath $Package).Path
$out = Join-Path $root ('verification/package-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $out -ErrorAction Stop | Out-Null
$archiveEvidence = $null
if (Test-Path -LiteralPath $Package -PathType Leaf) {
    if ([IO.Path]::GetExtension($Package) -ine '.zip') { throw "Expected a release ZIP or package directory: $Package" }
    $archiveHash = (Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash.ToLowerInvariant()
    $sidecar = "$Package.sha256"
    if (Test-Path -LiteralPath $sidecar -PathType Leaf) {
        $expectedHash = ((Get-Content -LiteralPath $sidecar -Raw).Trim() -split '\s+', 2)[0]
        if ($archiveHash -ine $expectedHash) { throw "Release ZIP checksum mismatch: $Package" }
    }
    $archiveEvidence = [ordered]@{path=$Package; sha256=$archiveHash}
    $extracted = Join-Path $out 'Extracted Windows Release'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($Package, $extracted)
    $Package = $extracted
}
$work = Join-Path $out 'empty-working-directory'
New-Item -ItemType Directory -Path $work | Out-Null
$manifest = Get-Content -LiteralPath (Join-Path $Package 'RELEASE_MANIFEST.json') -Raw | ConvertFrom-Json
if ($manifest.product -cne 'Harvester' -or $manifest.entry_points.default -cne 'gui' -or $manifest.entry_points.executable -cne 'Harvester.exe') { throw 'Expected a Harvester dashboard release manifest' }
$actualPaths=@(Get-ChildItem -LiteralPath $Package -File -Recurse | ForEach-Object { $_.FullName.Substring($Package.Length+1) -replace '\\','/' } | Sort-Object)
$expectedPaths=@(@($manifest.files.path) + @('RELEASE_MANIFEST.json') | Sort-Object)
if (Compare-Object -ReferenceObject $expectedPaths -DifferenceObject $actualPaths) { throw 'Package path set differs from the exact manifest' }
foreach ($file in $manifest.files) {
    $path = Join-Path $Package $file.path
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing package file $($file.path)" }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $file.sha256 -or (Get-Item -LiteralPath $path).Length -ne $file.bytes) { throw "Package hash/size mismatch: $($file.path)" }
}
if (Get-ChildItem -LiteralPath $Package -File -Recurse | Where-Object { $_.Name -ieq 'DirectML.dll' -or $_.Extension -in @('.py','.pyc','.pyd') }) { throw 'Package contains unresolved DirectML or Python binaries/source' }
if ($actualPaths -match '^tests/') { throw 'Private test fixtures found in release package' }
$checks = @()
if (-not $ExpectedLabels) { $ExpectedLabels = Join-Path $root 'tests/fixtures/ground_truth.csv' }
$ExpectedLabels = (Resolve-Path -LiteralPath $ExpectedLabels).Path
$pinned = if ([IO.Path]::GetExtension($ExpectedLabels) -ieq '.csv') {
    @(Import-Csv -LiteralPath $ExpectedLabels)
} else {
    @((Get-Content -LiteralPath $ExpectedLabels -Raw | ConvertFrom-Json).cases)
}
if (@($pinned).Count -ne 24 -or @($pinned.file | Sort-Object -Unique).Count -ne 24) { throw 'Expected 24 unique labeled screenshots' }
$exe = Join-Path $Package 'Harvester.exe'
$binaryVersion = (Get-Item -LiteralPath $exe).VersionInfo
if ($binaryVersion.ProductVersion -cne $manifest.version -or $binaryVersion.FileVersion -cne $manifest.version) { throw 'Windows executable and package versions differ' }
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ine $manifest.executable_sha256) { throw 'Executable differs from the manifest binary identity' }
$hasDashboard = $manifest.entry_points.default -eq 'gui'
if ($hasDashboard) {
    $sourceFiles = Get-Content -LiteralPath (Join-Path $Package 'SOURCE_IDENTITY.json') -Raw | ConvertFrom-Json
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
    try {
        $faces = @($manifest.embedded_fonts | ForEach-Object { $_.source } | Sort-Object)
        $expectedFaces = @('assets/fonts/Inter-Bold.ttf','assets/fonts/Inter-ExtraBold.ttf','assets/fonts/Inter-Medium.ttf','assets/fonts/Inter-SemiBold.ttf') | Sort-Object
        if (($faces -join ',') -cne ($expectedFaces -join ',')) { throw 'Expected all four Inter weights in the release manifest' }
        $phosphorLicense = Get-Content -LiteralPath (Join-Path $Package 'notices/phosphor/LICENSE.txt') -Raw
        if (-not $phosphorLicense.Contains('MIT License') -or -not $phosphorLicense.Contains('Copyright (c) 2023 Phosphor Icons')) { throw 'Missing Phosphor icon license' }
        foreach ($font in $manifest.embedded_fonts) {
            $source = @($sourceFiles | Where-Object { $_.path -ceq $font.source })
            if ($source.Count -ne 1 -or $source[0].sha256 -ine $font.sha256 -or $source[0].bytes -ne $font.bytes) { throw "Missing source identity for $($font.name)" }
            if ($font.offset -lt 0 -or $font.bytes -le 0 -or $font.bytes -gt ($reader.BaseStream.Length - $font.offset)) { throw "Invalid embedded range for $($font.name)" }
            $reader.BaseStream.Position = $font.offset
            $bytes = $reader.ReadBytes($font.bytes)
            $memory = [IO.MemoryStream]::new($bytes)
            try { $hash = (Get-FileHash -InputStream $memory -Algorithm SHA256).Hash } finally { $memory.Dispose() }
            if ($hash -ine $font.sha256) { throw "Embedded font bytes differ for $($font.name)" }
            if ((Get-Content -LiteralPath (Join-Path $Package $font.license) -Raw) -notmatch 'SIL OPEN FONT LICENSE') { throw "Missing font license for $($font.name)" }
        }
    } finally { $reader.Dispose() }
}
$oldEnvironment = @{}
Get-ChildItem Env: | Where-Object { $_.Name -match '^(COC_|ORT_|PYTHON)' -or $_.Name -in @('PATH','VIRTUAL_ENV') } | ForEach-Object { $oldEnvironment[$_.Name]=$_.Value; Remove-Item -LiteralPath "Env:$($_.Name)" }
$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
$cleanPath = $env:PATH
$passed = $false
function Run-Check([string]$Name,[string[]]$Arguments,[int]$ExpectedExit=0,[string]$Stdin) {
    $stdout = Join-Path $out "$Name.stdout.log"; $stderr = Join-Path $out "$Name.stderr.log"
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName=$exe
    $info.Arguments=($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $info.WorkingDirectory=$work
    $info.UseShellExecute=$false; $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
    $info.RedirectStandardInput=[bool]$Stdin
    $process=New-Object Diagnostics.Process
    $process.StartInfo=$info
    if (-not $process.Start()) { throw "Could not start $Name" }
    $process.Handle | Out-Null
    $stdoutTask=$process.StandardOutput.ReadToEndAsync(); $stderrTask=$process.StandardError.ReadToEndAsync()
    if ($Stdin) { $process.StandardInput.Write([IO.File]::ReadAllText($Stdin)); $process.StandardInput.Close() }
    $modules = @{}
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        while (-not $process.HasExited) {
            try {
                $process.Refresh()
                foreach ($module in $process.Modules) {
                    if ($module.ModuleName -match 'onnxruntime|directml|^vcruntime|^msvcp') { $modules[$module.ModuleName]=$module.FileName }
                }
            } catch { }
            if ($clock.Elapsed.TotalSeconds -gt 120) { $process.Kill(); throw "Package check timed out: $Name" }
            Start-Sleep -Milliseconds 20
            $process.Refresh()
        }
        $process.WaitForExit()
        [IO.File]::WriteAllText($stdout,$stdoutTask.Result)
        [IO.File]::WriteAllText($stderr,$stderrTask.Result)
        $exit=$process.ExitCode
        $entry=[ordered]@{name=$Name; arguments=$Arguments; exit_code=$exit; expected_exit=$ExpectedExit; seconds=$clock.Elapsed.TotalSeconds; stdout=$stdout; stderr=$stderr; modules=$modules}
        $script:checks += $entry
        if ($exit -ne $ExpectedExit) { throw "$Name exit=$exit, expected=$ExpectedExit" }
        if ($Name -like 'regression-*') {
            $rows=@(Get-Content -LiteralPath $stdout | ForEach-Object { try { $_ | ConvertFrom-Json } catch { } })
            $summary=$rows | Where-Object { $_.kind -eq 'summary' } | Select-Object -Last 1
            if (-not $summary.pass -or $summary.files -ne 24 -or $summary.correct -ne 48 -or $summary.progress_negatives -ne 24) { throw "Incorrect corpus result: $Name" }
            if ($pinned) {
                $actual=@($rows | Where-Object { $_.kind -eq 'case' })
                if ($actual.Count -ne 24 -or @($actual.file | Sort-Object -Unique).Count -ne 24) { throw "Missing or duplicate corpus rows: $Name" }
                foreach ($expected in $pinned) {
                    $row=@($actual | Where-Object { $_.file -ceq $expected.file })
                    if ($row.Count -ne 1 -or $row[0].actual[0] -ne $expected.gold -or $row[0].actual[1] -ne $expected.elixir -or $row[0].progress_hit -ne $false) { throw "Independent label mismatch: $Name / $($expected.file)" }
                }
            }
            $loaded=$modules['onnxruntime.dll']
            if (-not $loaded -or (Resolve-Path -LiteralPath $loaded).Path -ine (Join-Path $Package 'assets/runtime/onnxruntime.dll')) { throw "Local packaged ORT load not observed: $Name ($loaded)" }
            $directml=$modules['DirectML.dll']
            if ($directml -and $directml -ine "$env:SystemRoot\System32\DirectML.dll") { throw "Non-system DirectML loaded: $Name ($directml)" }
            if (($Name -eq 'regression-gpu' -or ($Gpu -and $Name -eq 'regression-auto')) -and -not $directml) { throw "Inbox DirectML load not observed during GPU/auto inference: $Name" }
            $err=Get-Content -LiteralPath $stderr -Raw
            $modelMatch=[regex]::Match($err,'(?m)^\[ocr\] model=(.+)\r?$')
            if (-not $modelMatch.Success -or (Resolve-Path -LiteralPath $modelMatch.Groups[1].Value.Trim()).Path -ine (Resolve-Path -LiteralPath (Join-Path $Package 'assets/models/ch_PP-OCRv3_rec_infer.onnx')).Path) { throw "Packaged model path not selected: $Name" }
        }
        Write-Host "$Name exit=$exit"
    } finally { $process.Dispose() }
}
try {
    $env:HARVESTER_TEST_FIXTURES = $fixtures
    Run-Check 'help' @('--help')
    Run-Check 'version' @('--version')
    if ((Get-Content -LiteralPath (Join-Path $out 'version.stdout.log') -Raw).Trim() -cne "Harvester $($manifest.version)") { throw 'CLI and package versions differ' }
    if ($hasDashboard) {
        $help = Get-Content -LiteralPath (Join-Path $out 'help.stdout.log') -Raw
        if ($help -notmatch '--menu\b' -or $help -notmatch '--run\b') { throw 'Missing console entry points in CLI help output' }
        if ($help -match '--calibrate\b') { throw 'Packaged CLI still exposes Next calibration' }
        $runnerConfig = Join-Path $Package 'config.json'
        $configSource = @($sourceFiles | Where-Object { $_.path -ceq 'config.example.json' })
        $configHash = (Get-FileHash -LiteralPath $runnerConfig -Algorithm SHA256).Hash
        if ($configSource.Count -ne 1 -or $configSource[0].sha256 -ine $configHash -or (Get-FileHash -LiteralPath (Join-Path $root 'config.example.json') -Algorithm SHA256).Hash -ine $configHash) { throw 'Packaged settings differ from the tracked configuration template' }
        $defaults = Get-Content -LiteralPath $runnerConfig -Raw | ConvertFrom-Json
        if ($defaults.attack_type -cne 'single_edge') { throw 'Expected the Single Edge attack type by default' }
        if ($defaults.window_title -cne '' -or $defaults.min_gold -ne 2000000 -or $defaults.min_elixir -ne 2000000 -or $defaults.max_skips -ne 200) { throw 'Expected an unselected window and the default loot thresholds and skip limit' }
        if ($defaults.auto_attack -isnot [bool] -or $defaults.auto_attack -or $defaults.auto_wall_upgrades -isnot [bool] -or $defaults.auto_wall_upgrades -or $defaults.wall_storage_percent -ne 90) { throw 'Expected independent opt-ins disabled and a 90 percent wall storage trigger' }
        if ($defaults.panel_timeout -ne 20) { throw 'Expected a default loot detection timeout of 20 seconds' }
        if ($defaults.PSObject.Properties['regions']) { throw 'Default Next detection should use the image alone' }
        Run-Check 'unselected-runner' @('--run','--config',$runnerConfig) 1
        if ((Get-Content -LiteralPath (Join-Path $out 'unselected-runner.stderr.log') -Raw) -notmatch 'game window') { throw 'Explicit runner did not report the missing game window' }
        $dashboard = Join-Path $out 'dashboard'
        & (Join-Path $PSScriptRoot 'verify-gui.ps1') -Executable $exe -ConfigTemplate (Join-Path $Package 'config.json') -OutputDirectory $dashboard
        $checks += [ordered]@{name='dashboard'; exit_code=0; expected_exit=0; report=(Join-Path $dashboard 'result.json')}
    }
    Run-Check 'invalid-backend' @('--selftest','--backend','not-a-backend') 2
    Run-Check 'unknown-option' @('--unknown-option') 2
    Run-Check 'platform-selftest' @('--platform-selftest')
    Run-Check 'selftest-cpu' @('--selftest','--backend','cpu')
    $battleResult = Join-Path $root 'tests/fixtures/home/attack/result-rewards.png'
    Run-Check 'inspect-battle-rewards' @('--inspect-image',$battleResult,'--backend','cpu')
    $reading = Get-Content -LiteralPath (Join-Path $out 'inspect-battle-rewards.stdout.log') -Raw | ConvertFrom-Json
    if (($reading.battle_rewards.base -join ',') -cne '465656,771722,7555' -or
        ($reading.battle_rewards.bonus -join ',') -cne '288000,288000,2160') {
        throw 'Packaged result OCR differs from the base or bonus reward labels'
    }
    $env:COC_ORT_PROFILE_DIR = Join-Path $out 'profiles-cpu'
    Run-Check 'regression-cpu' @('--regression','--backend','cpu')
    if ($Gpu) {
        $env:COC_ORT_PROFILE_DIR = Join-Path $out 'profiles-gpu'
        Run-Check 'regression-gpu' @('--regression','--backend','gpu')
    }
    $env:COC_ORT_PROFILE_DIR = Join-Path $out 'profiles-auto'
    Run-Check 'regression-auto' @('--regression','--backend','auto')
    Remove-Item Env:COC_ORT_PROFILE_DIR
    $config = Join-Path $out 'menu-config.json'; Copy-Item -LiteralPath (Join-Path $Package 'config.json') -Destination $config
    $before=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json).stay_visible
    $inputFile = Join-Path $out 'menu-input.txt'; "1`n4`n6`n6`n0" | Set-Content -LiteralPath $inputFile -Encoding ASCII
    Run-Check 'menu-safe-options' @('--menu','--backend','cpu','--config',$config) 0 $inputFile
    $after=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json).stay_visible
    if ($before -ne $after) { throw 'Two menu visibility toggles did not round-trip' }
    $providerReports = @()
    foreach ($directory in @(Get-ChildItem -LiteralPath $out -Directory -Filter 'profiles-*')) {
        foreach ($profile in @(Get-ChildItem -LiteralPath $directory.FullName -File -Filter '*.json')) {
            $events=Get-Content -LiteralPath $profile.FullName -Raw | ConvertFrom-Json
            $providers=@($events | Where-Object { $_.cat -eq 'Node' -and $_.args.provider } | Group-Object { $_.args.provider } | ForEach-Object { [ordered]@{provider=$_.Name; node_events=$_.Count} })
            $providerReports += [ordered]@{profile=$profile.FullName; providers=$providers}
        }
    }
    if ($Gpu) {
        $gpuReports=@($providerReports | Where-Object { $_.profile -like '*profiles-gpu*native-gpu*' })
        $dml=@($gpuReports.providers | Where-Object { $_.provider -eq 'DmlExecutionProvider' -and $_.node_events -gt 0 })
        if ($dml.Count -eq 0) { throw 'Packaged forced GPU inference has no actual DirectML node evidence' }
    }
    $providerReports | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $out 'provider-events.json') -Encoding UTF8
    $passed = $true
} finally {
    $env:HARVESTER_TEST_FIXTURES = $priorFixtures
    Get-ChildItem Env: | Where-Object { $_.Name -match '^(COC_|ORT_|PYTHON)' -or $_.Name -in @('PATH','VIRTUAL_ENV') } | ForEach-Object { Remove-Item -LiteralPath "Env:$($_.Name)" }
    foreach ($name in $oldEnvironment.Keys) { [Environment]::SetEnvironmentVariable($name,$oldEnvironment[$name],'Process') }
    $systemDll=Join-Path $env:SystemRoot 'System32/DirectML.dll'
    $inboxEvidence = if (Test-Path -LiteralPath $systemDll -PathType Leaf) {
        [ordered]@{path=$systemDll; version=(Get-Item -LiteralPath $systemDll).VersionInfo.FileVersion; sha256=(Get-FileHash -LiteralPath $systemDll -Algorithm SHA256).Hash.ToLowerInvariant()}
    } else { $null }
    $labelEvidence=[ordered]@{path=$ExpectedLabels; sha256=(Get-FileHash -LiteralPath $ExpectedLabels -Algorithm SHA256).Hash.ToLowerInvariant(); fixtures=$fixtures; comparison='Compared both observed loot values against the reference labels for all 24 screenshots'}
    [ordered]@{schema='harvester-package-verification/v1'; reference_labels=$labelEvidence; archive=$archiveEvidence; package=$Package; executable_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant(); package_manifest_sha256=(Get-FileHash -LiteralPath (Join-Path $Package 'RELEASE_MANIFEST.json') -Algorithm SHA256).Hash.ToLowerInvariant(); source_identity_sha256=(Get-FileHash -LiteralPath (Join-Path $Package 'SOURCE_IDENTITY.json') -Algorithm SHA256).Hash.ToLowerInvariant(); passed=$passed; path=$cleanPath; working_directory=$work; inbox_directml=$inboxEvidence; checks=$checks} | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $out 'result.json') -Encoding UTF8
    Write-Host "EVIDENCE=$out"
}
if (-not $passed) { exit 1 }
