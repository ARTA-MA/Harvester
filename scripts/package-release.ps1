param(
    [string]$Destination,
    [string]$Executable,
    [string]$EnvironmentScript,
    [string]$CoreReport
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ($EnvironmentScript) { . (Resolve-Path -LiteralPath $EnvironmentScript).Path }
$manifestPath = Join-Path $root 'Cargo.toml'
$metadataText = & cargo.exe metadata --locked --format-version 1 --manifest-path $manifestPath --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Cargo dependency inventory failed' }
$metadata = $metadataText | ConvertFrom-Json
$appPackage = $metadata.packages | Where-Object { $_.manifest_path -ieq $manifestPath }
if (-not $appPackage) { throw 'Application manifest was missing from Cargo metadata' }
if (-not $Destination) { $Destination = Join-Path $root "dist/Harvester-$($appPackage.version)-windows-x64" }
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination).TrimEnd('\','/')
$archive = "$Destination.zip"
$checksum = "$archive.sha256"
foreach ($outputPath in @($Destination, $archive, $checksum)) {
    if (Test-Path -LiteralPath $outputPath) { throw "Release output already exists: $outputPath" }
}
if (-not $Executable) {
    $messages = & cargo.exe build --locked --release --bin harvester --manifest-path $manifestPath --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw 'Cargo release build failed' }
    $artifact = $messages | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'harvester' -and $_.executable } | Select-Object -Last 1
    $Executable = $artifact.executable
}
if (-not $Executable -or -not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw 'Release executable not found' }
$binaryVersion = (Get-Item -LiteralPath $Executable).VersionInfo
if ($binaryVersion.ProductVersion -cne $appPackage.version -or $binaryVersion.FileVersion -cne $appPackage.version) {
    throw "Windows executable version must match Cargo package version $($appPackage.version)"
}
if ($CoreReport) {
    $report = Get-Content -LiteralPath $CoreReport -Raw | ConvertFrom-Json
    $exeHash = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
    if (-not $report.passed -or -not $report.source_stable -or $report.executable_sha256 -ine $exeHash) {
        throw 'The provided core verification report does not certify this executable and a stable source tree'
    }
    $tested = @{}
    foreach ($inputFile in $report.source_sha256) { $tested[$inputFile.path] = $inputFile.sha256 }
    $sources = @(& (Join-Path $PSScriptRoot 'build-inputs.ps1'))
    if ($tested.Count -ne $sources.Count) { throw 'Package and core verification source file sets differ' }
    foreach ($source in $sources) {
        $relative = $source.Substring($root.Length+1) -replace '\\','/'
        if ($tested[$relative] -ine (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash) {
            throw "Source changed since core verification: $source"
        }
    }
}
function New-ReleaseFiles([string]$Destination, [string]$archive, [string]$checksum) {
    New-Item -ItemType Directory -Path $Destination -ErrorAction Stop | Out-Null
    function Copy-Payload([string]$Source, [string]$Relative) {
        if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) { throw "Missing payload: $Source" }
        $target = Join-Path $Destination $Relative
        New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
        Copy-Item -LiteralPath $Source -Destination $target -ErrorAction Stop
    }
    Copy-Payload $Executable 'Harvester.exe'
    Copy-Payload (Join-Path $root 'config.example.json') 'config.json'
    # Include only the public documentation and its linked media.
    foreach ($name in @(
        'README.md', 'CHANGELOG.md', 'LICENSE', 'docs/ui-2.0.md',
        'media/dashboard.png', 'media/statistics.png', 'media/scouting-session.png',
        'docs/images/ui-2.0/settings.png', 'docs/images/ui-2.0/editor.png', 'docs/images/ui-2.0/activity.png',
        'docs/media/harvester-2.0-match.gif', 'docs/media/harvester-2.0.gif',
        'docs/media/harvester-2.0.jpg', 'docs/media/harvester-2.0.mp4', 'docs/media/harvester-2.0-match.mp4'
    )) {
        Copy-Payload (Join-Path $root $name) $name
    }
    foreach ($folder in @('assets/models','assets/selftest')) {
        Get-ChildItem -LiteralPath (Join-Path $root $folder) -File | Sort-Object Name | ForEach-Object { Copy-Payload $_.FullName (Join-Path $folder $_.Name) }
    }
    foreach ($name in @('onnxruntime.dll','onnxruntime_providers_shared.dll','LICENSE','ThirdPartyNotices.txt')) {
        Copy-Payload (Join-Path $root "assets/runtime/$name") "assets/runtime/$name"
    }
    foreach ($notice in @('paddleocr/LICENSE','opencv/LICENSE','fonts/outfit/OFL.txt','fonts/russoone/OFL.txt','fonts/inter/OFL.txt','phosphor/LICENSE.txt')) {
        Copy-Payload (Join-Path $root "notices/$notice") "notices/$notice"
    }
    $dependencies = @()
    foreach ($package in @($metadata.packages | Where-Object { $_.id -ne $appPackage.id } | Sort-Object name,version)) {
        $crateRoot = Split-Path -Parent $package.manifest_path
        $licenseFiles = @(Get-ChildItem -LiteralPath $crateRoot -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)([._-]|$)' } | Sort-Object Name)
        if ($licenseFiles.Count -eq 0) { throw "No license text found for $($package.name) $($package.version)" }
        $included = @()
        foreach ($license in $licenseFiles) {
            $relative = "notices/rust/$($package.name)-$($package.version)/$($license.Name)"
            Copy-Payload $license.FullName $relative
            $included += $relative
        }
        $dependencies += [ordered]@{name=$package.name; version=$package.version; license=$package.license; source=$package.source; license_files=$included}
    }
    ConvertTo-Json -InputObject $dependencies -Depth 8 | Set-Content -LiteralPath (Join-Path $Destination 'notices/rust-dependencies.json') -Encoding UTF8
    $sourceFiles = @('config.example.json') + @(& (Join-Path $PSScriptRoot 'build-inputs.ps1') | ForEach-Object { $_.Substring($root.Length+1) })
    $sourceIdentity = @($sourceFiles | Sort-Object | ForEach-Object { $p=Join-Path $root $_; [ordered]@{path=$_ -replace '\\','/'; bytes=(Get-Item -LiteralPath $p).Length; sha256=(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant()} })
    $sourceIdentity | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Destination 'SOURCE_IDENTITY.json') -Encoding UTF8
    $payload = @(Get-ChildItem -LiteralPath $Destination -File -Recurse | Sort-Object FullName | ForEach-Object { [ordered]@{path=$_.FullName.Substring($Destination.TrimEnd('\','/').Length+1) -replace '\\','/'; bytes=$_.Length; sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()} })
    $fonts = @(
        [ordered]@{name='Inter Medium'; source='assets/fonts/Inter-Medium.ttf'; license='notices/fonts/inter/OFL.txt'},
        [ordered]@{name='Inter SemiBold'; source='assets/fonts/Inter-SemiBold.ttf'; license='notices/fonts/inter/OFL.txt'},
        [ordered]@{name='Inter Bold'; source='assets/fonts/Inter-Bold.ttf'; license='notices/fonts/inter/OFL.txt'},
        [ordered]@{name='Inter ExtraBold'; source='assets/fonts/Inter-ExtraBold.ttf'; license='notices/fonts/inter/OFL.txt'}
    )
    # Latin-1 preserves every byte for an ordinal search, including embedded zeroes.
    $byteEncoding = [Text.Encoding]::GetEncoding(28591)
    $executableData = $byteEncoding.GetString([IO.File]::ReadAllBytes((Join-Path $Destination 'Harvester.exe')))
    foreach ($font in $fonts) {
        $fontFile = Join-Path $root $font.source
        $fontData = [IO.File]::ReadAllBytes($fontFile)
        $font.offset = $executableData.IndexOf($byteEncoding.GetString($fontData), [StringComparison]::Ordinal)
        if ($font.offset -lt 0 -or $fontData.Length -eq 0) { throw "Embedded font missing from the executable: $($font.name)" }
        if ((Get-Content -LiteralPath (Join-Path $Destination $font.license) -Raw) -notmatch 'SIL OPEN FONT LICENSE') { throw "Missing OFL license for $($font.name)" }
        $font.bytes = $fontData.Length
        $font.sha256 = (Get-FileHash -LiteralPath $fontFile -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $manifest = [ordered]@{
        schema='harvester-release/v1'; product='Harvester'; version=$appPackage.version; target='x86_64-pc-windows-msvc';
        entry_points=[ordered]@{default='gui'; executable='Harvester.exe'; console_menu='--menu'; console_runner='--run'};
        embedded_fonts=$fonts;
        executable_sha256=(Get-FileHash -LiteralPath (Join-Path $Destination 'Harvester.exe') -Algorithm SHA256).Hash.ToLowerInvariant();
        runtime='onnxruntime-directml 1.24.4 / C API24'; bundled_directml=$false;
        system_requirements=@('Windows 11 x64','Microsoft Visual C++ 2015-2022 x64 runtime','DirectML acceleration requires compatible Windows inbox DirectML, Direct3D 12, DXGI and an adapter/driver. CPU inference and automatic CPU fallback can run without DirectML.');
        manifest_scope='Every payload file except RELEASE_MANIFEST.json itself; verify the archive with its external SHA256 file';
        files=$payload
    }
    $manifest | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $Destination 'RELEASE_MANIFEST.json') -Encoding UTF8
    Add-Type -AssemblyName System.IO.Compression
    $stream = [IO.File]::Open($archive, [IO.FileMode]::CreateNew)
    $zip = New-Object IO.Compression.ZipArchive($stream,[IO.Compression.ZipArchiveMode]::Create,$false)
    try {
        foreach ($file in @(Get-ChildItem -LiteralPath $Destination -File -Recurse | Sort-Object FullName)) {
            $relative = $file.FullName.Substring($Destination.TrimEnd('\','/').Length+1) -replace '\\','/'
            $entry = $zip.CreateEntry($relative,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $input = [IO.File]::OpenRead($file.FullName); $output = $entry.Open()
            try { $input.CopyTo($output) } finally { $output.Dispose(); $input.Dispose() }
        }
    } finally { $zip.Dispose(); $stream.Dispose() }
    $hash=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $checksumStream = [IO.File]::Open($checksum, [IO.FileMode]::CreateNew)
    try {
        $checksumBytes = [Text.Encoding]::ASCII.GetBytes("$hash  $([IO.Path]::GetFileName($archive))" + [Environment]::NewLine)
        $checksumStream.Write($checksumBytes, 0, $checksumBytes.Length)
    } finally { $checksumStream.Dispose() }
}

$parentDirectory = [IO.Path]::GetDirectoryName($Destination)
if (-not $parentDirectory) { throw 'Choose a release folder below a drive root' }
[IO.Directory]::CreateDirectory($parentDirectory) | Out-Null
$stageName = '.harvester-package-' + [guid]::NewGuid().ToString('N')
$stage = (New-Item -ItemType Directory -Path (Join-Path $parentDirectory $stageName) -ErrorAction Stop).FullName
$stagedDirectory = Join-Path $stage ([IO.Path]::GetFileName($Destination))
$stagedArchive = "$stagedDirectory.zip"
$stagedChecksum = "$stagedArchive.sha256"
$publishedArchive = $false
$publishedChecksum = $false
try {
    New-ReleaseFiles $stagedDirectory $stagedArchive $stagedChecksum
    $hash = ((Get-Content -LiteralPath $stagedChecksum -Raw).Trim() -split '\s+', 2)[0]

    # Publish complete files on the same volume. Each rename refuses an existing destination.
    [IO.File]::Move($stagedArchive, $archive)
    $publishedArchive = $true
    [IO.File]::Move($stagedChecksum, $checksum)
    $publishedChecksum = $true
    [IO.Directory]::Move($stagedDirectory, $Destination)
} catch {
    if ($publishedChecksum) { [IO.File]::Move($checksum, $stagedChecksum) }
    if ($publishedArchive) { [IO.File]::Move($archive, $stagedArchive) }
    throw
} finally {
    $ownedStage = Get-Item -LiteralPath $stage
    if ($ownedStage.Parent.FullName -ieq $parentDirectory -and $ownedStage.Name -ceq $stageName) {
        Remove-Item -LiteralPath $ownedStage.FullName -Recurse -Force
    }
}
Write-Host "PACKAGE=$Destination"
Write-Host "ARCHIVE=$archive"
Write-Host "ARCHIVE_SHA256=$hash"
