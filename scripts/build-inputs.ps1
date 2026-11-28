$root = Split-Path -Parent $PSScriptRoot
$paths = @((Join-Path $root 'Cargo.toml'), (Join-Path $root 'Cargo.lock'), (Join-Path $root 'build.rs'))
$paths += (Get-ChildItem -LiteralPath (Join-Path $root 'src') -File -Recurse).FullName
$paths += (Get-ChildItem -LiteralPath (Join-Path $root 'assets/home') -File -Recurse).FullName
$paths += (Get-ChildItem -LiteralPath (Join-Path $root 'assets/fonts') -Filter '*.ttf' -File).FullName
$paths += (Get-ChildItem -LiteralPath (Join-Path $root 'assets/windows') -File).FullName
$paths | Sort-Object -Unique
