param(
    [ValidateSet('linux/amd64', 'linux/arm64')][string]$Platform,
    [string]$SourceRevision = '',
    [string]$OutputDirectory,
    [string]$EvidenceDirectory,
    [switch]$Help
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($Help) {
    Write-Output 'Usage: build_package.ps1 [-Platform linux/amd64|linux/arm64] [-SourceRevision FULL_SHA] [-OutputDirectory DIR] [-EvidenceDirectory DIR]'
    exit 0
}

$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
$owner = [guid]::NewGuid().ToString('N')
$stage = $null
$evidencePath = $null
$outputPath = $null
$builtImageId = $null
$loadedImageId = $null
$previousReleaseId = $null
$releaseTagChanged = $false
$published = $false
$packageWritten = $false
$succeeded = $false
$dockerPath = $null
$temporaryTag = "xcx-runtime-build:$owner"
$releaseTag = $null

function Require([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function Quote-NativeArgument([string]$Value) {
    $escaped = [regex]::Replace($Value, '(\\*)"', '$1$1\"')
    $escaped = [regex]::Replace($escaped, '(\\+)$', '$1$1')
    return '"' + $escaped + '"'
}

function Invoke-Native {
    param([string]$Step, [string]$Executable, [string[]]$Arguments, [int]$TimeoutSeconds = 30)
    $startInfo = New-Object Diagnostics.ProcessStartInfo
    $startInfo.FileName = $Executable
    $startInfo.Arguments = ($Arguments | ForEach-Object { Quote-NativeArgument $_ }) -join ' '
    $startInfo.WorkingDirectory = $projectRoot
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.StandardOutputEncoding = New-Object Text.UTF8Encoding($false)
    $startInfo.StandardErrorEncoding = New-Object Text.UTF8Encoding($false)
    $startInfo.EnvironmentVariables['BUILDX_METADATA_PROVENANCE'] = 'max'
    $startInfo.EnvironmentVariables['BUILDX_METADATA_WARNINGS'] = '1'
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $startInfo
    $stdoutWriter = New-Object IO.StreamWriter((Join-Path $evidencePath "$Step.stdout.log"), $false, (New-Object Text.UTF8Encoding($false)))
    $stderrWriter = New-Object IO.StreamWriter((Join-Path $evidencePath "$Step.stderr.log"), $false, (New-Object Text.UTF8Encoding($false)))
    $stdoutWriter.AutoFlush = $true
    $stderrWriter.AutoFlush = $true
    $started = $false
    try {
        $started = $process.Start()
        Require $started "Could not start $Step."
        $streams = @(
            [pscustomobject]@{ Reader = $process.StandardOutput; Writer = $stdoutWriter; Task = $process.StandardOutput.ReadLineAsync(); Ended = $false },
            [pscustomobject]@{ Reader = $process.StandardError; Writer = $stderrWriter; Task = $process.StandardError.ReadLineAsync(); Ended = $false }
        )
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $nextProgress = 30
        while (-not $process.HasExited -or @($streams | Where-Object { -not $_.Ended }).Count -gt 0) {
            foreach ($stream in $streams) {
                while (-not $stream.Ended -and $stream.Task.IsCompleted) {
                    $line = $stream.Task.GetAwaiter().GetResult()
                    if ($null -eq $line) { $stream.Ended = $true } else {
                        $stream.Writer.WriteLine($line)
                        $stream.Task = $stream.Reader.ReadLineAsync()
                    }
                }
            }
            Require ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds) "$Step exceeded its time limit; inspect $evidencePath"
            if ($timer.Elapsed.TotalSeconds -ge $nextProgress) {
                Write-Host "$Step is running ($([int]$timer.Elapsed.TotalSeconds) s); logs: $evidencePath"
                $nextProgress += 30
            }
            Start-Sleep -Milliseconds 50
        }
        Require ($process.ExitCode -eq 0) "$Step exited $($process.ExitCode); inspect $evidencePath"
    } finally {
        if ($started -and -not $process.HasExited) { $process.Kill(); $null = $process.WaitForExit(2000) }
        $stdoutWriter.Dispose()
        $stderrWriter.Dispose()
        $process.Dispose()
    }
}

function Read-StepText([string]$Step) {
    return [IO.File]::ReadAllText((Join-Path $evidencePath "$Step.stdout.log"), [Text.Encoding]::UTF8).Trim()
}

function Read-TagId([string]$Tag, [string]$Step) {
    Invoke-Native $Step $dockerPath @('image', 'ls', '--no-trunc', '--quiet', $Tag)
    $identity = Read-StepText $Step
    Require (-not $identity -or $identity -match '^sha256:[a-f0-9]{64}$') 'Unexpected image tag identity.'
    return $identity
}

try {
    Require ($env:OS -eq 'Windows_NT') 'Use build_package.sh on Linux or macOS.'
    $architectures = @{ x86_64 = 'amd64'; amd64 = 'amd64'; aarch64 = 'arm64'; arm64 = 'arm64' }
    $nativeCpu = $env:PROCESSOR_ARCHITECTURE
    if ($env:PROCESSOR_ARCHITEW6432) { $nativeCpu = $env:PROCESSOR_ARCHITEW6432 }
    $nativeArch = $architectures[$nativeCpu.ToLowerInvariant()]
    Require ($null -ne $nativeArch) 'Unsupported native architecture.'
    if (-not $Platform) { $Platform = "linux/$nativeArch" }
    Require ($Platform -eq "linux/$nativeArch") 'The platform must match the native host; build the other archive on a matching machine.'
    Require (-not $SourceRevision -or $SourceRevision -match '^(?:[a-fA-F0-9]{40}|[a-fA-F0-9]{64})$') 'Source revision must be a full Git SHA.'
    $version = [IO.File]::ReadAllText((Join-Path $projectRoot 'lib/VERSION')).Trim()
    Require ($version -match '^[0-9][a-zA-Z0-9._-]{0,63}$') 'Invalid lib/VERSION for an archive name.'
    $artifactName = "xcx-runtime-$version-linux-$nativeArch.tar.gz"
    if (-not $OutputDirectory) { $OutputDirectory = Join-Path $PSScriptRoot 'dist' }
    $outputPath = [IO.Path]::GetFullPath($OutputDirectory)
    $archivePath = Join-Path $outputPath $artifactName
    Require (-not (Test-Path -LiteralPath $archivePath)) "Archive already exists: $archivePath"
    $checker = Join-Path $projectRoot 'tools/docker/runtime/check_runtime.ps1'
    Require ((Test-Path -LiteralPath $checker -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $projectRoot 'tests/fixtures/docker/runtime.xcx') -PathType Leaf)) 'Runtime qualification inputs are missing.'
    $dockerPath = (Get-Command docker.exe -CommandType Application | Select-Object -First 1).Source
    $tarPath = (Get-Command tar.exe -CommandType Application | Select-Object -First 1).Source
    if (-not $EvidenceDirectory) { $EvidenceDirectory = Join-Path $projectRoot "temp/docker-runtime-package/$owner" }
    $evidencePath = [IO.Path]::GetFullPath($EvidenceDirectory)
    $null = [IO.Directory]::CreateDirectory($evidencePath)
    $null = [IO.Directory]::CreateDirectory($outputPath)
    $stage = Join-Path $outputPath ".xcx-runtime-package-$owner"
    Require (-not (Test-Path -LiteralPath $stage)) 'Staging directory already exists.'
    $null = [IO.Directory]::CreateDirectory($stage)
    [IO.File]::WriteAllText((Join-Path $stage 'owner'), $owner)
    $releaseTag = "xcx-runtime:$version-linux-$nativeArch"
    if (-not $env:DOCKER_CONTEXT -and $env:DOCKER_HOST) { Require ($env:DOCKER_HOST -match '^(npipe|unix)://') 'A local Docker daemon is required.' }
    Invoke-Native 'context' $dockerPath @('context', 'inspect')
    $contexts = Read-StepText 'context' | ConvertFrom-Json
    Require (@($contexts).Count -eq 1) 'Expected one local Docker context.'
    $context = @($contexts)[0]
    Require ($context.Endpoints.docker.Host -match '^(npipe|unix)://') 'A local Docker context is required.'
    Invoke-Native 'daemon' $dockerPath @('info', '--format', '{{json .}}')
    $daemon = Read-StepText 'daemon' | ConvertFrom-Json
    Require ($daemon.OSType -eq 'linux' -and $architectures[$daemon.Architecture.ToLowerInvariant()] -eq $nativeArch) 'Docker daemon architecture must match the native host.'
    Invoke-Native 'builders' $dockerPath @('buildx', 'ls', '--format', '{{json .}}')
    $builders = @((Read-StepText 'builders') -split '\r?\n' | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.Name -eq $context.Name })
    Require ($builders.Count -gt 0) 'The current Docker context has no built-in builder.'
    foreach ($builder in $builders) {
        Require ($builder.Driver -eq 'docker') 'The current context must use its local built-in Docker builder.'
        foreach ($builderNode in $builder.Nodes) { Require ($builderNode.Endpoint -eq $context.Name) 'The builder endpoint must match the local Docker context.' }
    }
    Invoke-Native 'versions' $dockerPath @('version', '--format', '{{json .}}')
    Invoke-Native 'compose' $dockerPath @('compose', 'version')
    Write-Host "Building XCX $version for $Platform. Evidence: $evidencePath"
    Invoke-Native 'build' $dockerPath @(
        'buildx', 'build', '--builder', $context.Name, '--file', (Join-Path $PSScriptRoot 'Dockerfile'),
        '--platform', $Platform, '--build-arg', "XCX_VERSION=$version", '--build-arg', "SOURCE_REVISION=$SourceRevision",
        '--metadata-file', (Join-Path $evidencePath 'build-metadata.json'), '--tag', $temporaryTag,
        '--progress', 'plain', '--provenance=false', '--sbom=false', '--load', $projectRoot
    ) -TimeoutSeconds 3300
    Invoke-Native 'built-image' $dockerPath @('image', 'inspect', $temporaryTag)
    $builtImages = Read-StepText 'built-image' | ConvertFrom-Json
    Require (@($builtImages).Count -eq 1) 'Expected one built image.'
    $builtImageId = @($builtImages)[0].Id
    $previousReleaseId = Read-TagId $releaseTag 'previous-image'
    Invoke-Native 'tag' $dockerPath @('image', 'tag', $builtImageId, $releaseTag)
    $releaseTagChanged = $true
    $savedTar = Join-Path $stage 'image.tar'
    $packedArchive = Join-Path $stage $artifactName
    Invoke-Native 'save' $dockerPath @('image', 'save', '--output', $savedTar, $releaseTag) -TimeoutSeconds 300
    Invoke-Native 'archive-manifest' $tarPath @('-xOf', $savedTar, 'manifest.json')
    $manifest = Read-StepText 'archive-manifest' | ConvertFrom-Json
    Require (@($manifest).Count -eq 1 -and @($manifest[0].RepoTags).Count -eq 1 -and $manifest[0].RepoTags[0] -eq $releaseTag) 'Unexpected Docker archive manifest.'
    $configEntry = $manifest[0].Config
    Require ($configEntry -match '^(?:blobs/sha256/([a-f0-9]{64})|([a-f0-9]{64})\.json)$') 'Unexpected Docker archive config path.'
    $configHash = $matches[1]
    if (-not $configHash) { $configHash = $matches[2] }
    Invoke-Native 'archive-config' $tarPath @('-xOf', $savedTar, $configEntry)
    $archiveConfig = Read-StepText 'archive-config' | ConvertFrom-Json
    Require ($archiveConfig.os -eq 'linux' -and $archiveConfig.architecture -eq $nativeArch -and $archiveConfig.config.Labels.'org.opencontainers.image.version' -eq $version) 'Saved archive platform/version mismatch.'
    $inputStream = [IO.File]::OpenRead($savedTar)
    try {
        $outputStream = [IO.File]::Open($packedArchive, [IO.FileMode]::CreateNew)
        try {
            $gzipStream = New-Object IO.Compression.GZipStream($outputStream, [IO.Compression.CompressionLevel]::Optimal, $true)
            try { $inputStream.CopyTo($gzipStream) } finally { $gzipStream.Dispose() }
        } finally { $outputStream.Dispose() }
    } finally { $inputStream.Dispose() }
    Invoke-Native 'load' $dockerPath @('image', 'load', '--input', $packedArchive) -TimeoutSeconds 300
    Invoke-Native 'loaded-image' $dockerPath @('image', 'inspect', $releaseTag)
    $loadedImages = Read-StepText 'loaded-image' | ConvertFrom-Json
    Require (@($loadedImages).Count -eq 1) 'Expected one imported image.'
    $loadedImageId = @($loadedImages)[0].Id
    Write-Host 'Checking the image imported from the compressed archive.'
    & $checker -Image $loadedImageId -Platform $Platform -Report (Join-Path $evidencePath 'qualification.json')
    Require ($LASTEXITCODE -eq 0) "Runtime qualification failed; inspect $evidencePath"
    $qualification = Get-Content -LiteralPath (Join-Path $evidencePath 'qualification.json') -Raw | ConvertFrom-Json
    Require ($qualification.status -eq 'passed' -and $qualification.image_id -eq $loadedImageId -and @($qualification.checks).Count -eq 8) 'Qualification report does not match the imported image.'
    $package = [ordered]@{
        schema = 1; status = 'passed'; version = $version; platform = $Platform; archive = $artifactName
        archive_sha256 = (Get-FileHash -LiteralPath $packedArchive -Algorithm SHA256).Hash.ToLowerInvariant()
        image_config_digest = "sha256:$configHash"; image_store_id = $loadedImageId
        built_image_store_id = $builtImageId; image_tag = $releaseTag; source_revision = $SourceRevision
    }
    [IO.File]::WriteAllText((Join-Path $evidencePath 'package.json'), ($package | ConvertTo-Json -Depth 5) + [Environment]::NewLine, (New-Object Text.UTF8Encoding($false)))
    $packageWritten = $true
    [IO.File]::Move($packedArchive, $archivePath)
    $published = $true
    $succeeded = $true
    Write-Host "Package ready: $archivePath"
    Write-Host "Local image: $releaseTag"
    Write-Host "Evidence: $evidencePath"
} catch {
    Write-Host "[FAIL] $($_.Exception.Message)"
    if ($evidencePath -and (Test-Path -LiteralPath $evidencePath)) { [IO.File]::WriteAllText((Join-Path $evidencePath 'failure.txt'), $_.Exception.Message) }
} finally {
    try {
        if (-not $published -and $releaseTagChanged) {
            $currentTagId = Read-TagId $releaseTag 'cleanup-release-inspect'
            Require ($currentTagId -eq $builtImageId -or ($loadedImageId -and $currentTagId -eq $loadedImageId)) 'Release tag changed outside this run; leaving it untouched.'
            if ($previousReleaseId) { Invoke-Native 'cleanup-release' $dockerPath @('image', 'tag', $previousReleaseId, $releaseTag) }
            else { Invoke-Native 'cleanup-release' $dockerPath @('image', 'rm', $releaseTag) }
        }
    } catch { $succeeded = $false; Write-Host "[FAIL] $($_.Exception.Message)" }
    try {
        if ($builtImageId) {
            Require ((Read-TagId $temporaryTag 'cleanup-build-inspect') -eq $builtImageId) 'Temporary tag ownership changed; leaving it untouched.'
            Invoke-Native 'cleanup-build' $dockerPath @('image', 'rm', $temporaryTag)
        }
    } catch { $succeeded = $false; Write-Host "[FAIL] $($_.Exception.Message)" }
    try {
        if ($stage) {
            $stagePath = [IO.Path]::GetFullPath($stage)
            Require ($stagePath.StartsWith($outputPath.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) 'Staging cleanup escapes its output directory.'
            Require ([IO.File]::ReadAllText((Join-Path $stagePath 'owner')) -eq $owner) 'Refusing to remove unowned staging.'
            [IO.Directory]::Delete($stagePath, $true)
        }
    } catch { $succeeded = $false; Write-Host "[FAIL] $($_.Exception.Message)" }
    if (-not $succeeded -and $packageWritten) {
        $package.status = 'failed'
        [IO.File]::WriteAllText((Join-Path $evidencePath 'package.json'), ($package | ConvertTo-Json -Depth 5) + [Environment]::NewLine, (New-Object Text.UTF8Encoding($false)))
    }
}
if ($succeeded) { exit 0 }
exit 1
