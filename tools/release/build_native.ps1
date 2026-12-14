param(
    [Parameter(Mandatory = $true)][ValidateSet('windows', 'linux', 'macos')][string]$Platform,
    [Parameter(Mandatory = $true)][ValidateSet('amd64', 'arm64')][string]$Architecture,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Iscc = 'ISCC.exe'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$version = [IO.File]::ReadAllText((Join-Path $root 'lib/VERSION')).Trim()
if ($version -notmatch '^\d+\.\d+(?:[a-z](?:\.\d+)?|\.\d+)$') { throw 'Invalid release version.' }
$native = [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
$expected = @{ amd64 = 'X64'; arm64 = 'Arm64' }[$Architecture]
if ($native -ne $expected) { throw "Expected native $expected, got $native." }
$os = [Runtime.InteropServices.RuntimeInformation]::OSDescription
if (($Platform -eq 'windows' -and $os -notmatch 'Windows') -or
    ($Platform -eq 'linux' -and -not $IsLinux) -or
    ($Platform -eq 'macos' -and -not $IsMacOS)) { throw 'Package platform must match the native host.' }
if ($Platform -ne 'linux' -and $Architecture -ne @{ windows = 'amd64'; macos = 'arm64' }[$Platform]) {
    throw 'Unsupported native package architecture.'
}
$outPath = [IO.Path]::GetFullPath($Out)
if (Test-Path -LiteralPath $outPath) { throw "Output already exists: $outPath" }
$binary = Join-Path $root ('target/release/xcx' + $(if ($Platform -eq 'windows') { '.exe' }))
$machine = @{ amd64 = 'x86_64'; arm64 = 'aarch64' }[$Architecture]
$reported = & $binary --version
if ($LASTEXITCODE -ne 0 -or $reported -cne "xcx $version ($Platform/$machine)") {
    throw "Binary version/platform mismatch: $reported"
}
[IO.Directory]::CreateDirectory($outPath) | Out-Null
$rawName = switch ($Platform) {
    windows { 'xcx.exe' }
    linux { if ($Architecture -eq 'amd64') { 'xcx-linux' } else { 'xcx-linux-arm64' } }
    macos { 'xcx-macos' }
}
Push-Location $root
try {
    if ($Platform -eq 'windows') {
        & $Iscc "/O$outPath" 'packaging/windows/xcx-setup.iss'
        if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed.' }
        $package = Join-Path $outPath "xcx-setup-v$version.exe"
    } else {
        $arguments = @("packaging/$Platform/build_package.sh")
        if ($Platform -eq 'linux') { $arguments += @('--architecture', $Architecture) }
        & bash @arguments
        if ($LASTEXITCODE -ne 0) { throw 'Native package build failed.' }
        $installer = "xcx-installer-$Platform"
        $staging = Join-Path $root "packaging/$Platform/dist/$installer"
        $library = Join-Path $root 'lib'
        $packagedLibrary = Join-Path $staging 'lib'
        $packageFiles = @(Get-ChildItem -LiteralPath $packagedLibrary -File -Recurse -Force)
        $sourceFiles = @(Get-ChildItem -LiteralPath $library -File -Recurse -Force | Where-Object {
            [IO.Path]::GetRelativePath($library, $_.FullName).Replace('\', '/') -cnotmatch '^pax/(new|src/demo)/'
        })
        if ($packageFiles.Count -ne $sourceFiles.Count) { throw 'Packaged library file count differs.' }
        foreach ($source in $sourceFiles) {
            $relative = [IO.Path]::GetRelativePath($library, $source.FullName)
            $copy = Join-Path $packagedLibrary $relative
            if ((Get-FileHash -LiteralPath $copy).Hash -cne (Get-FileHash -LiteralPath $source.FullName).Hash) {
                throw "Packaged library differs: $relative"
            }
        }
        foreach ($required in @('install.sh', 'resources/LICENSE.txt', 'resources/README.txt')) {
            if (-not (Test-Path -LiteralPath (Join-Path $staging $required) -PathType Leaf)) { throw "Missing package input: $required" }
        }
        if ((Get-FileHash (Join-Path $staging 'xcx')).Hash -cne (Get-FileHash $binary).Hash) { throw 'Packaged binary differs.' }
        $suffix = if ($Platform -eq 'linux') { "-$Architecture" } else { '' }
        $package = Join-Path $outPath "$installer$suffix-v$version.tar.gz"
        Copy-Item -LiteralPath (Join-Path $root "packaging/$Platform/dist/$installer$suffix-v$version.tar.gz") -Destination $package
        & tar -tzf $package
        if ($LASTEXITCODE -ne 0) { throw 'Package archive validation failed.' }
    }
    if (-not (Test-Path -LiteralPath $package -PathType Leaf)) { throw 'Native installer was not produced.' }
    Copy-Item -LiteralPath $binary -Destination (Join-Path $outPath $rawName)
} finally {
    Pop-Location
}
