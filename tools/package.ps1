# Builds the release and writes the release assets to dist\:
#   Purge_<version>_x64.exe  the portable exe (nothing to install)
#   Purge_<version>_x64.zip  the same exe with LICENSE and README.md
#   SHA256SUMS.txt           checksums of both
param([string]$Target = "x86_64-pc-windows-msvc")
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\.."
Push-Location $root
# cargo reports progress on stderr, which Windows PowerShell 5.1 turns into
# errors under "Stop"; judge the build by its exit code instead.
$ErrorActionPreference = "Continue"
try { cargo build --release --locked --target $Target 2>&1 | Out-Host } finally { Pop-Location }
if ($LASTEXITCODE) { throw "build failed" }
$ErrorActionPreference = "Stop"

$exe = Join-Path $root "target\$Target\release\purge.exe"
$ver = (Get-Item $exe).VersionInfo.ProductVersion
$arch = if ($Target -like "aarch64*") { "arm64" } else { "x64" }
$dist = Join-Path $root "dist"
$stage = Join-Path $dist ".stage"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, "$root\LICENSE", "$root\README.md" $stage

$zip = Join-Path $dist "Purge_${ver}_${arch}.zip"
$portable = Join-Path $dist "Purge_${ver}_${arch}.exe"
Remove-Item $zip, $portable -ErrorAction SilentlyContinue
Get-ChildItem $stage | Compress-Archive -DestinationPath $zip
Copy-Item $exe $portable
Remove-Item $stage -Recurse -Force
$sums = foreach ($f in $portable, $zip) { "{0}  {1}" -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLowerInvariant(), (Split-Path $f -Leaf) }
[IO.File]::WriteAllText((Join-Path $dist "SHA256SUMS.txt"), (($sums -join "`n") + "`n"))
"Packaged $portable, $zip and SHA256SUMS.txt"
