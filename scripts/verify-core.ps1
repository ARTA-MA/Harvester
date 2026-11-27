param([string]$EnvironmentScript, [switch]$Gpu)
$ErrorActionPreference = 'Stop'
if ($EnvironmentScript) { . (Resolve-Path -LiteralPath $EnvironmentScript).Path }
$root = Split-Path -Parent $PSScriptRoot
$env:CARGO_BUILD_JOBS = '2'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $root "verification\core-$stamp"
New-Item -ItemType Directory -Path $out -ErrorAction Stop | Out-Null
$cargo = (Get-Command cargo.exe -ErrorAction Stop).Source
$manifest = Join-Path $root 'Cargo.toml'
$exe = $null
$checks = @()
function Get-SourceHashes {
    $files = @(& (Join-Path $PSScriptRoot 'build-inputs.ps1'))
    Get-FileHash -LiteralPath $files -Algorithm SHA256 | ForEach-Object {
        [ordered]@{path=$_.Path.Substring($root.Length+1) -replace '\\','/'; sha256=$_.Hash.ToLowerInvariant()}
    }
}
$sourceBefore = @(Get-SourceHashes)
function Invoke-Check([string]$Name, [string]$Program, [string[]]$Arguments) {
    $stdout = Join-Path $out "$Name.stdout.log"
    $stderr = Join-Path $out "$Name.stderr.log"
    $start = Get-Date
    $commandLine = ($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $p = Start-Process -FilePath $Program -ArgumentList $commandLine -WorkingDirectory $root -Wait -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    $script:checks += [ordered]@{name=$Name; program=$Program; arguments=$Arguments; exit_code=$p.ExitCode; seconds=((Get-Date)-$start).TotalSeconds; stdout=$stdout; stderr=$stderr}
    Write-Host "$Name exit=$($p.ExitCode)"
    if ($p.ExitCode -ne 0) { throw "$Name failed; see $stderr and $stdout" }
}
$passed = $false
try {
    Invoke-Check 'fmt' $cargo @('fmt','--manifest-path',$manifest,'--','--check')
    Invoke-Check 'check' $cargo @('check','--locked','--manifest-path',$manifest,'-j','2')
    Invoke-Check 'clippy' $cargo @('clippy','--locked','--manifest-path',$manifest,'--all-targets','-j','2','--','-D','warnings')
    Invoke-Check 'tests' $cargo @('test','--locked','--manifest-path',$manifest,'-j','2','--','--test-threads=1')
    Invoke-Check 'release-build' $cargo @('build','--release','--locked','--manifest-path',$manifest,'-j','2','--bin','harvester','--message-format=json-render-diagnostics')
    $artifact = Get-Content -LiteralPath (Join-Path $out 'release-build.stdout.log') | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'harvester' -and $_.executable } | Select-Object -Last 1
    $exe = $artifact.executable
    if (-not $exe) { throw 'Cargo did not report the Harvester executable' }
    Invoke-Check 'help' $exe @('--help')
    # verify-gui starts inbox Windows PowerShell with the proper module paths when called from pwsh.
    $powershell = if ($PSVersionTable.PSEdition -eq 'Core') { Join-Path $PSHOME 'pwsh.exe' } else { Join-Path $PSHOME 'powershell.exe' }
    Invoke-Check 'dashboard' $powershell @('-NoLogo','-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'verify-gui.ps1'),'-Executable',$exe,'-OutputDirectory',(Join-Path $out 'dashboard'))
    $env:COC_SMOKE_CAPTURE = Join-Path $out 'synthetic-printwindow.png'
    Invoke-Check 'platform-selftest' $exe @('--platform-selftest')
    Remove-Item Env:COC_SMOKE_CAPTURE
    Invoke-Check 'selftest-cpu' $exe @('--selftest','--backend','cpu')
    Invoke-Check 'regression-cpu' $exe @('--regression','--backend','cpu')
    if ($Gpu) {
        $env:COC_ORT_PROFILE_DIR = Join-Path $out 'profiles'
        Invoke-Check 'regression-gpu-profiled' $exe @('--regression','--backend','gpu')
        Remove-Item Env:COC_ORT_PROFILE_DIR
        $profile = Get-ChildItem -LiteralPath (Join-Path $out 'profiles') -Filter 'native-gpu*.json' | Select-Object -First 1
        if (-not $profile) { throw 'Native DirectML profile was not created' }
        $events = Get-Content -LiteralPath $profile.FullName -Raw | ConvertFrom-Json
        $providers = @($events | Where-Object { $_.cat -eq 'Node' -and $_.args.provider } | Group-Object { $_.args.provider } | ForEach-Object { [ordered]@{provider=$_.Name; node_events=$_.Count} })
        $dml = @($providers | Where-Object { $_.provider -eq 'DmlExecutionProvider' })
        if ($dml.Count -ne 1 -or $dml[0].node_events -le 0) { throw 'No actual DirectML node events in native profile' }
        [ordered]@{profile=$profile.FullName; providers=$providers; actual_directml_nodes_verified=$true} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $out 'gpu-providers.json') -Encoding UTF8
    }
    $passed = $true
} finally {
    $hashes = @(Get-SourceHashes)
    $stable = ($sourceBefore | ConvertTo-Json -Compress) -ceq ($hashes | ConvertTo-Json -Compress)
    $passed = $passed -and $stable
    $exeHash = if ($exe -and (Test-Path -LiteralPath $exe -PathType Leaf)) { (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() } else { $null }
    [ordered]@{schema='harvester-core/v1'; timestamp=(Get-Date).ToString('o'); passed=$passed; checks=$checks; source_stable=$stable; source_sha256_before=$sourceBefore; source_sha256=$hashes; executable=$exe; executable_sha256=$exeHash} | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $out 'result.json') -Encoding UTF8
    Write-Host "Evidence: $out"
}
if (-not $passed) { exit 1 }
