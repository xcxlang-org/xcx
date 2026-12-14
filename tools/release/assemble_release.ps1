param(
    [Parameter(Mandatory = $true)][string]$Artifacts,
    [Parameter(Mandatory = $true)][string]$Out,
    [switch]$IncludeDocker,
    [switch]$IncludeFreeBSD,
    [string]$Signatures = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$version = [IO.File]::ReadAllText((Join-Path $root 'lib/VERSION')).Trim()
if ($version -notmatch '^\d+\.\d+(?:[a-z](?:\.\d+)?|\.\d+)$') { throw 'Invalid release version.' }
$artifactsPath = (Resolve-Path -LiteralPath $Artifacts).Path
$outPath = [IO.Path]::GetFullPath($Out)
if (Test-Path -LiteralPath $outPath) { throw "Output already exists: $outPath" }
$names = @(
    'xcx.exe', 'xcx-linux', 'xcx-linux-arm64', 'xcx-macos',
    "xcx-setup-v$version.exe",
    "xcx-installer-linux-amd64-v$version.tar.gz",
    "xcx-installer-linux-arm64-v$version.tar.gz",
    "xcx-installer-macos-v$version.tar.gz"
)
if ($IncludeDocker) {
    $names += "xcx-runtime-$version-linux-amd64.tar.gz", "xcx-runtime-$version-linux-arm64.tar.gz"
}
if ($IncludeFreeBSD) { $names += 'xcx-freebsd', "xcx-installer-freebsd-v$version.tar.gz" }
$inputs = @(Get-ChildItem -LiteralPath $artifactsPath -File -Recurse)
if ($inputs.Count -ne $names.Count) { throw "Expected $($names.Count) release files, got $($inputs.Count)." }
$selected = foreach ($name in $names) {
    $matches = @($inputs | Where-Object { $_.Name -ceq $name })
    if ($matches.Count -ne 1) { throw "Expected exactly one release file: $name" }
    if ($matches[0].Length -eq 0 -or ($matches[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Invalid release file: $name"
    }
    $matches[0]
}
[IO.Directory]::CreateDirectory($outPath) | Out-Null
$payload = Join-Path $outPath 'assets'
[IO.Directory]::CreateDirectory($payload) | Out-Null
foreach ($file in $selected) { Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $payload $file.Name) }
$encoding = [Text.UTF8Encoding]::new($false)
$sortedNames = [string[]]$names.Clone()
[Array]::Sort($sortedNames, [StringComparer]::Ordinal)
foreach ($algorithm in @('SHA256', 'SHA512')) {
    $lines = foreach ($name in $sortedNames) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $payload $name) -Algorithm $algorithm).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    [IO.File]::WriteAllText((Join-Path $payload "checksums.$($algorithm.ToLowerInvariant())"), ($lines -join "`n") + "`n", $encoding)
}
$signatureNames = @()
if ($Signatures) {
    $signaturePath = (Resolve-Path -LiteralPath $Signatures).Path
    $key = Join-Path $signaturePath 'xcx-release.minisign.pub'
    foreach ($algorithm in @('sha256', 'sha512')) {
        $signature = Join-Path $signaturePath "checksums.$algorithm.minisig"
        & minisign -Vm (Join-Path $payload "checksums.$algorithm") -x $signature -p $key
        if ($LASTEXITCODE -ne 0) { throw "Invalid $algorithm checksum signature." }
        $signatureNames += "checksums.$algorithm.minisig"
    }
    $signatureNames += 'xcx-release.minisign.pub'
    foreach ($name in $signatureNames) { Copy-Item -LiteralPath (Join-Path $signaturePath $name) -Destination (Join-Path $payload $name) }
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$bundle = Join-Path $outPath "xcx-release-v$version.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($payload, $bundle)
$archive = [IO.Compression.ZipFile]::OpenRead($bundle)
try {
    if ($archive.Entries.Count -ne $names.Count + 2 + $signatureNames.Count) { throw 'Incomplete release bundle.' }
    foreach ($entry in $archive.Entries) {
        $stream = $entry.Open()
        $hasher = [Security.Cryptography.SHA256]::Create()
        try { $hash = [BitConverter]::ToString($hasher.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $hasher.Dispose() }
        if ($hash -cne (Get-FileHash -LiteralPath (Join-Path $payload $entry.FullName)).Hash) {
            throw "Release bundle verification failed: $($entry.FullName)"
        }
    }
} finally {
    $archive.Dispose()
}
foreach ($algorithm in @('SHA256', 'SHA512')) {
    $hash = (Get-FileHash -LiteralPath $bundle -Algorithm $algorithm).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$bundle.$($algorithm.ToLowerInvariant())", "$hash  $([IO.Path]::GetFileName($bundle))`n", $encoding)
}
Write-Output "Prepared $($names.Count) release assets, two checksum sheets and $([IO.Path]::GetFileName($bundle))."
