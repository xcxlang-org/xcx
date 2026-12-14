param(
    [string]$Image,
    [ValidateSet('linux/amd64', 'linux/arm64')][string]$Platform,
    [string]$Report,
    [switch]$Help
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($Help) {
    Write-Output 'Usage: check_runtime.ps1 -Image IMAGE -Platform linux/amd64|linux/arm64 [-Report FILE]'
    exit 0
}
if (-not $Image -or -not $Platform) {
    Write-Error 'Image and Platform are required.' -ErrorAction Continue
    exit 2
}

$ownerLabel = 'org.xcx.runtime-check'
$owner = [guid]::NewGuid().ToString('N')
$containers = New-Object 'System.Collections.Generic.List[string]'
$volumes = New-Object 'System.Collections.Generic.List[string]'
$checkReport = [ordered]@{
    status = 'failed'
    scope = "This Docker daemon's native Linux architecture only"
    platform = $Platform
    requested_image = $Image
    checker = 'powershell'
    shutdown_profile = @{ drain_ms = 2000; cancellation_ms = 5000; docker_stop_timeout_seconds = 10 }
    checks = New-Object 'System.Collections.Generic.List[object]'
    exits = New-Object 'System.Collections.Generic.List[object]'
}
$dockerPath = $null
$httpClient = $null
$imageId = $null
$fixture = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../../tests/fixtures/docker/runtime.xcx'))

function Assert-Check([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function ConvertTo-NativeArgument([string]$Value) {
    $escaped = [regex]::Replace($Value, '(\\*)"', '$1$1\"')
    $escaped = [regex]::Replace($escaped, '(\\+)$', '$1$1')
    return '"' + $escaped + '"'
}

function Invoke-Docker {
    param([string[]]$Arguments, [int]$TimeoutSeconds = 30, [switch]$AllowFailure)
    $startInfo = New-Object Diagnostics.ProcessStartInfo
    $startInfo.FileName = $dockerPath
    $startInfo.Arguments = ($Arguments | ForEach-Object { ConvertTo-NativeArgument $_ }) -join ' '
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.StandardOutputEncoding = New-Object Text.UTF8Encoding($false)
    $startInfo.StandardErrorEncoding = New-Object Text.UTF8Encoding($false)
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $startInfo
    try {
        Assert-Check ($process.Start()) 'Could not start Docker CLI.'
        $stdoutTask = $process.StandardOutput.ReadToEndAsync()
        $stderrTask = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
            $process.Kill()
            $null = $process.WaitForExit(2000)
            throw "Docker command timed out: $($Arguments[0])"
        }
        Assert-Check ([Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdoutTask, $stderrTask), 2000)) 'Docker output did not close.'
        $result = [pscustomobject]@{ Code = $process.ExitCode; Out = $stdoutTask.Result; Err = $stderrTask.Result }
        if ($result.Code -ne 0 -and -not $AllowFailure) {
            throw "Docker $($Arguments[0]) exited $($result.Code): $($result.Err)"
        }
        return $result
    } finally {
        $process.Dispose()
    }
}

function Read-Inspection([string]$Name, [string]$Kind = 'container') {
    $items = (Invoke-Docker -Arguments @($Kind, 'inspect', $Name)).Out | ConvertFrom-Json
    Assert-Check (@($items).Count -eq 1) 'Expected exactly one inspected resource.'
    return @($items)[0]
}

function Add-Passed([string]$Name, $Details = $null) {
    $checkReport.checks.Add(@{ name = $Name; details = $Details })
    Write-Host "[PASS] $Name"
}

function Wait-Check([scriptblock]$Predicate, [string]$Message, [int]$TimeoutSeconds = 10) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        if (& $Predicate) { return }
        Start-Sleep -Milliseconds 50
    }
    throw $Message
}

function Start-HttpRequest([int]$Port, [string]$Path, $Payload = $null, [int]$TimeoutMs = 12000) {
    $method = [Net.Http.HttpMethod]::Get
    if ($null -ne $Payload) { $method = [Net.Http.HttpMethod]::Post }
    $message = New-Object Net.Http.HttpRequestMessage($method, "http://127.0.0.1:$Port$Path")
    if ($null -ne $Payload) {
        $message.Content = New-Object Net.Http.StringContent(($Payload | ConvertTo-Json -Depth 10 -Compress), [Text.Encoding]::UTF8, 'application/json')
    }
    $cancellation = New-Object Threading.CancellationTokenSource($TimeoutMs)
    $task = $httpClient.SendAsync($message, [Net.Http.HttpCompletionOption]::ResponseContentRead, $cancellation.Token)
    return [pscustomobject]@{ Task = $task; Message = $message; Cancellation = $cancellation; StatusCode = $null }
}

function Receive-HttpRequest($Pending) {
    $response = $null
    try {
        $response = $Pending.Task.GetAwaiter().GetResult()
        $Pending.StatusCode = [int]$response.StatusCode
        Assert-Check ([int]$response.StatusCode -eq 200) "Unexpected HTTP status: $([int]$response.StatusCode)"
        return ($response.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json)
    } finally {
        if ($null -ne $response) { $response.Dispose() }
        $Pending.Message.Dispose()
        $Pending.Cancellation.Dispose()
    }
}

function Get-HttpResponse([int]$Port, [string]$Path, $Payload = $null, [int]$TimeoutMs = 12000) {
    return Receive-HttpRequest (Start-HttpRequest $Port $Path $Payload $TimeoutMs)
}

function New-Server([string]$Suffix, [string]$Volume) {
    $name = "xcx-check-$owner-$Suffix"
    $containers.Add($name)
    $null = Invoke-Docker -Arguments @(
        'create', '--name', $name, '--label', "$ownerLabel=$owner",
        '--pull', 'never', '--platform', $Platform, '--init',
        '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges:true',
        '--memory', '536870912', '--memory-swap', '536870912', '--cpus', '1', '--pids-limit', '256',
        '--ulimit', 'core=0', '--log-driver', 'local', '--log-opt', 'max-size=10m', '--log-opt', 'max-file=3',
        '--tmpfs', '/tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777',
        '--mount', "type=bind,source=$fixture,target=/app/runtime.xcx,readonly",
        '--mount', "type=volume,source=$Volume,target=/app/data",
        '--publish', '127.0.0.1::8080', '--stop-timeout', '10',
        '--env', 'XCX_SHUTDOWN_GRACE_MS=2000', '--env', 'XCX_WATCHDOG_DEBUG=1',
        $imageId, 'runtime.xcx', '--threshold=1', '--no-inline'
    )
    $null = Invoke-Docker -Arguments @('start', $name)
    $info = Read-Inspection $name
    $bindings = @($info.NetworkSettings.Ports.'8080/tcp')
    Assert-Check ($bindings.Count -eq 1 -and $bindings[0].HostIp -eq '127.0.0.1') 'Port must use local IPv4 loopback.'
    $port = [int]$bindings[0].HostPort
    Wait-Check {
        Assert-Check (Read-Inspection $name).State.Running 'Container exited during startup.'
        try { return (Get-HttpResponse $port '/health' $null 300).ok -eq $true } catch { return $false }
    } 'HTTP server did not become ready.' 20
    return [pscustomobject]@{ Name = $name; Port = $port }
}

function Test-Marker([string]$Name, [string]$FileName) {
    return (Invoke-Docker -Arguments @('exec', $Name, 'test', '-f', "/app/data/$FileName") -AllowFailure).Code -eq 0
}

function Wait-ContainerExit([string]$Name, [bool]$Success) {
    $exitCode = [int](Invoke-Docker -Arguments @('wait', $Name) -TimeoutSeconds 9).Out.Trim()
    Assert-Check (($exitCode -eq 0) -eq $Success) "Unexpected container exit status: $exitCode"
    Assert-Check ($exitCode -ne 137) 'Container was killed instead of observing the XCX deadline.'
    Assert-Check (-not (Read-Inspection $Name).State.OOMKilled) 'Container exhausted its memory budget.'
    $checkReport.exits.Add(@{ container = $Name; code = $exitCode })
}

function Test-RuntimeProfile([string]$Name) {
    $info = Read-Inspection $Name
    $settings = $info.HostConfig
    Assert-Check ($info.Image -eq $imageId) 'Container image identity changed.'
    Assert-Check ($info.Config.User -eq '10001:10001') 'Unexpected runtime UID/GID.'
    Assert-Check ($settings.ReadonlyRootfs -and $settings.Init) 'Read-only root/init missing.'
    Assert-Check (@($settings.CapDrop).Count -eq 1 -and $settings.CapDrop[0] -eq 'ALL') 'Capabilities were not dropped.'
    Assert-Check (-not $settings.Privileged -and -not $settings.CapAdd) 'Extra privilege detected.'
    Assert-Check ($settings.Memory -eq 536870912 -and $settings.MemorySwap -eq 536870912) 'Unexpected memory/swap budget.'
    Assert-Check ($settings.NanoCpus -eq 1000000000 -and $settings.PidsLimit -eq 256) 'Unexpected CPU/PID budget.'
    Assert-Check ($settings.LogConfig.Type -eq 'local' -and $settings.LogConfig.Config.'max-size' -eq '10m' -and $settings.LogConfig.Config.'max-file' -eq '3') 'Unexpected log rotation profile.'
    Assert-Check (@($settings.SecurityOpt | Where-Object { $_ -like 'no-new-privileges*' }).Count -gt 0) 'no-new-privileges is missing.'
    Assert-Check (@($settings.SecurityOpt | Where-Object { $_ -like '*seccomp*' }).Count -eq 0) 'Docker default seccomp is required.'
    $nativeProfile = (Invoke-Docker -Arguments @('exec', $Name, 'sh', '-ec', 'id -u; id -g; cat /proc/self/status; cat /proc/mounts')).Out
    Assert-Check ($nativeProfile -match '^10001\r?\n10001\r?\n') 'Native UID/GID mismatch.'
    Assert-Check ($nativeProfile -match '(?m)^CapEff:\s*0000000000000000\s*$') 'Effective capabilities are not empty.'
    Assert-Check ($nativeProfile -match '(?m)^NoNewPrivs:\s*1\s*$') 'Native no-new-privileges missing.'
    Assert-Check ($nativeProfile -match '(?m)^Seccomp:\s*2\s*$') 'Native seccomp filtering missing.'
    $rootMount = @($nativeProfile -split '\r?\n' | Where-Object { $_ -match '^\S+ / \S+ ' })
    Assert-Check ($rootMount.Count -eq 1 -and (($rootMount[0] -split '\s+')[3] -split ',') -contains 'ro') 'Native root mount is not read-only.'
    $tmpMount = @($nativeProfile -split '\r?\n' | Where-Object { $_ -match '^\S+ /tmp tmpfs ' })
    Assert-Check ($tmpMount.Count -eq 1) 'Restricted /tmp tmpfs is missing.'
    $tmpOptions = ($tmpMount[0] -split '\s+')[3] -split ','
    foreach ($option in @('rw', 'noexec', 'nosuid', 'nodev')) { Assert-Check ($tmpOptions -contains $option) "Missing /tmp option: $option" }
    $null = Invoke-Docker -Arguments @('exec', $Name, 'sh', '-ec', 'if touch /app/unexpected-write 2>/dev/null; then exit 1; fi; if touch /opt/xcx/unexpected-write 2>/dev/null; then exit 1; fi; touch /tmp/runtime-check; rm /tmp/runtime-check; cd /opt/xcx; sha256sum -c share/xcx/runtime.sha256')
    $cgroupCommand = @'
for f in /sys/fs/cgroup/memory.max /sys/fs/cgroup/memory.swap.max /sys/fs/cgroup/cpu.max /sys/fs/cgroup/pids.max /sys/fs/cgroup/memory.peak /sys/fs/cgroup/pids.current /sys/fs/cgroup/pids.peak /sys/fs/cgroup/memory/memory.limit_in_bytes /sys/fs/cgroup/memory/memory.memsw.limit_in_bytes /sys/fs/cgroup/memory/memory.max_usage_in_bytes /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us /sys/fs/cgroup/pids/pids.max /sys/fs/cgroup/pids/pids.current; do if [ -r "$f" ]; then printf '%s=' "$f"; cat "$f"; fi; done
'@
    $counters = @{}
    foreach ($line in ((Invoke-Docker -Arguments @('exec', $Name, 'sh', '-ec', $cgroupCommand)).Out -split '\r?\n')) {
        if ($line.Contains('=')) { $parts = $line -split '=', 2; $counters[$parts[0]] = $parts[1] }
    }
    if ($counters.ContainsKey('/sys/fs/cgroup/memory.max')) {
        Assert-Check ($counters['/sys/fs/cgroup/memory.max'] -eq '536870912' -and $counters['/sys/fs/cgroup/memory.swap.max'] -eq '0') 'Kernel memory/swap limits mismatch.'
        $cpuQuota = $counters['/sys/fs/cgroup/cpu.max'] -split '\s+'
        $pidLimit = $counters['/sys/fs/cgroup/pids.max']
    } else {
        Assert-Check ($counters['/sys/fs/cgroup/memory/memory.limit_in_bytes'] -eq '536870912' -and $counters['/sys/fs/cgroup/memory/memory.memsw.limit_in_bytes'] -eq '536870912') 'Kernel memory/swap limits mismatch.'
        $cpuQuota = @($counters['/sys/fs/cgroup/cpu/cpu.cfs_quota_us'], $counters['/sys/fs/cgroup/cpu/cpu.cfs_period_us'])
        $pidLimit = $counters['/sys/fs/cgroup/pids/pids.max']
    }
    Assert-Check ($pidLimit -eq '256' -and $cpuQuota.Count -eq 2 -and $cpuQuota[0] -eq $cpuQuota[1] -and $cpuQuota[0] -match '^[1-9][0-9]*$') 'Kernel CPU/PID limits mismatch.'
    $checkReport.resource_counters = $counters
    Add-Passed 'native UID, capabilities, seccomp, filesystem and resource limits'
    $mapsCommand = @'
for p in /proc/[0-9]*; do if [ "$(readlink "$p/exe" 2>/dev/null)" = /opt/xcx/bin/xcx ]; then cat "$p/maps"; printf '\nXCX_STATUS\n'; cat "$p/status"; exit 0; fi; done; exit 1
'@
    $processInfo = (Invoke-Docker -Arguments @('exec', $Name, 'sh', '-ec', $mapsCommand)).Out -split '\r?\nXCX_STATUS\r?\n', 2
    Assert-Check ($processInfo.Count -eq 2) 'Could not read the running XCX process status.'
    $jitMappings = @($processInfo[0] -split '\r?\n' | Where-Object { $_ -match '^\S+\s+\S*x\S*\s+\S+\s+\S+\s+\S+(?:\s+\[anon[^\r\n]*)?\s*$' })
    Assert-Check ($jitMappings.Count -gt 0) 'XCX has no anonymous executable JIT mapping after warmup.'
    $processCounters = @{}
    foreach ($line in ($processInfo[1] -split '\r?\n')) {
        if ($line -match '^(Threads|VmHWM|VmRSS|VmPeak|VmSize):\s*(.*)$') { $processCounters[$matches[1]] = $matches[2].Trim() }
    }
    $checkReport.process_counters = $processCounters
    Add-Passed 'executable JIT memory under the restricted profile' $jitMappings
}

try {
    Assert-Check ($env:OS -eq 'Windows_NT') 'Use the Bash checker on Linux and macOS.'
    $dockerPath = (Get-Command docker.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    Assert-Check (Test-Path -LiteralPath $fixture -PathType Leaf) 'Missing runtime qualification fixture.'
    Assert-Check (-not $fixture.Contains(',')) 'Docker bind source cannot contain commas.'
    if (-not $env:DOCKER_CONTEXT -and $env:DOCKER_HOST) {
        Assert-Check ($env:DOCKER_HOST -match '^(unix|npipe)://') 'Qualification requires a local Docker daemon.'
    }
    $context = (Invoke-Docker -Arguments @('context', 'inspect')).Out | ConvertFrom-Json
    Assert-Check (@($context)[0].Endpoints.docker.Host -match '^(unix|npipe)://') 'Qualification requires a local Docker context.'
    $checkReport.docker_versions = (Invoke-Docker -Arguments @('version', '--format', '{{json .}}')).Out | ConvertFrom-Json
    $checkReport.compose_version = (Invoke-Docker -Arguments @('compose', 'version', '--short')).Out.Trim()
    $daemon = (Invoke-Docker -Arguments @('info', '--format', '{{json .}}')).Out | ConvertFrom-Json
    $architectures = @{ x86_64 = 'amd64'; amd64 = 'amd64'; aarch64 = 'arm64'; arm64 = 'arm64' }
    $nativeCpu = $env:PROCESSOR_ARCHITECTURE
    if ($env:PROCESSOR_ARCHITEW6432) { $nativeCpu = $env:PROCESSOR_ARCHITEW6432 }
    $expected = $Platform.Split('/')[1]
    Assert-Check ($architectures[$nativeCpu.ToLowerInvariant()] -eq $expected) 'CLI host must natively match the selected architecture.'
    Assert-Check ($daemon.OSType -eq 'linux' -and $architectures[$daemon.Architecture.ToLowerInvariant()] -eq $expected) 'Daemon must run the selected Linux architecture natively.'
    Assert-Check (@($daemon.SecurityOptions | Where-Object { $_ -match '(^|,)name=seccomp(,|$)' -and $_ -match '(^|,)profile=builtin(,|$)' }).Count -gt 0) 'Docker built-in seccomp is required.'
    $runtimeImage = Read-Inspection $Image 'image'
    Assert-Check ($runtimeImage.Os -eq 'linux' -and $runtimeImage.Architecture -eq $expected) 'Image platform does not match the native target.'
    Assert-Check (@($runtimeImage.Config.Entrypoint).Count -eq 1 -and $runtimeImage.Config.Entrypoint[0] -eq '/opt/xcx/bin/xcx' -and $runtimeImage.Config.WorkingDir -eq '/app' -and $runtimeImage.Config.StopSignal -eq 'SIGTERM') 'Unexpected image runtime contract.'
    $imageId = $runtimeImage.Id
    $checkReport.image_id = $imageId
    $checkReport.repo_digests = @($runtimeImage.RepoDigests)
    $checkReport.image_labels = $runtimeImage.Config.Labels
    $checkReport.client_host = @{ os = 'Windows'; machine = $nativeCpu; architecture = $expected }
    $checkReport.daemon = $daemon | Select-Object Architecture, OSType, OperatingSystem, KernelVersion, CgroupVersion, SecurityOptions
    Add-Passed 'local image identity and matching native Docker architecture'
    Add-Type -AssemblyName System.Net.Http
    $httpHandler = New-Object Net.Http.HttpClientHandler
    $httpHandler.UseProxy = $false
    $httpClient = New-Object Net.Http.HttpClient($httpHandler)
    $httpClient.MaxResponseContentBufferSize = 8192
    $volumeName = "xcx-check-$owner-data"
    $volumes.Add($volumeName)
    $null = Invoke-Docker -Arguments @('volume', 'create', '--label', "$ownerLabel=$owner", $volumeName)
    $first = New-Server 'drain' $volumeName
    Test-RuntimeProfile $first.Name
    Wait-Check { (Invoke-Docker -Arguments @('logs', $first.Name)).Err.Contains('metric=peak resident set') } 'Memory watchdog did not report its Linux metric.'
    $unicodeWord = -join @([char]0x017c, [char]0x00f3, [char]0x0142, [char]0x0077)
    $payload = @{ message = 'quotes " $value | Unicode: ' + $unicodeWord; nested = @{ value = 7 } }
    $echo = Get-HttpResponse $first.Port '/echo' $payload
    Assert-Check ($echo.message -ceq $payload.message -and $echo.nested.value -eq 7 -and @($echo.PSObject.Properties).Count -eq 2 -and @($echo.nested.PSObject.Properties).Count -eq 1) 'HTTP JSON round trip changed data.'
    Assert-Check ((Get-HttpResponse $first.Port '/count').n -eq 0) 'New volume is not empty.'
    $pendingFirst = Start-HttpRequest $first.Port '/first'
    $pendingSecond = Start-HttpRequest $first.Port '/second'
    Wait-Check { (Test-Marker $first.Name 'first.started') -and (Test-Marker $first.Name 'second.started') } 'Two workers did not enter their handlers.'
    $shutdownTimer = [Diagnostics.Stopwatch]::StartNew()
    $null = Invoke-Docker -Arguments @('kill', '--signal', 'SIGTERM', $first.Name)
    Wait-Check {
        try { $null = Get-HttpResponse $first.Port '/health' $null 200; return $false } catch { return $true }
    } 'HTTP admission remained open after SIGTERM.' 1
    Assert-Check (Read-Inspection $first.Name).State.Running 'Admitted work was not drained.'
    $null = Invoke-Docker -Arguments @('exec', $first.Name, 'sh', '-ec', 'printf release > /app/data/release')
    Assert-Check ((Receive-HttpRequest $pendingFirst).drained -eq $true -and (Receive-HttpRequest $pendingSecond).drained -eq $true) 'Admitted requests did not complete.'
    Wait-ContainerExit $first.Name $true
    Assert-Check ((Invoke-Docker -Arguments @('logs', $first.Name)).Out -match '(?m)^runtime-check-ready checksum=50050000\r?$') 'Arithmetic/library checksum is missing.'
    Add-Passed 'JIT arithmetic and bundled library checksum' @{ checksum = 50050000 }
    Add-Passed 'two admitted workers drain and commit after SIGTERM' @{ elapsed_seconds = [math]::Round($shutdownTimer.Elapsed.TotalSeconds, 3) }
    $second = New-Server 'rollback' $volumeName
    Assert-Check ((Get-HttpResponse $second.Port '/count').n -eq 2) 'SQLite rows did not survive recreation.'
    Add-Passed 'HTTP JSON and SQLite persistence across container recreation'
    $pendingForce = Start-HttpRequest $second.Port '/force'
    Wait-Check { Test-Marker $second.Name 'forced.started' } 'Uncommitted transaction did not start.'
    $shutdownTimer.Restart()
    $null = Invoke-Docker -Arguments @('kill', '--signal', 'SIGTERM', $second.Name)
    Start-Sleep -Milliseconds 50
    Assert-Check (Read-Inspection $second.Name).State.Running 'Forced-work fixture exited inside its drain grace.'
    Wait-ContainerExit $second.Name $false
    Assert-Check ($shutdownTimer.Elapsed.TotalSeconds -le 8) 'XCX exceeded its shutdown budget and observation allowance.'
    $forceSucceeded = $false
    try { $null = Receive-HttpRequest $pendingForce; $forceSucceeded = $true } catch {
        Assert-Check ($pendingForce.StatusCode -ne 200) 'Cancelled transaction returned HTTP 200.'
    }
    Assert-Check (-not $forceSucceeded) 'Cancelled transaction unexpectedly returned success.'
    Add-Passed 'forced work exits nonzero within the declared cancellation budget' @{ elapsed_seconds = [math]::Round($shutdownTimer.Elapsed.TotalSeconds, 3) }
    $third = New-Server 'recovery' $volumeName
    Assert-Check ((Get-HttpResponse $third.Port '/count').n -eq 2) 'Cancelled transaction was committed.'
    Assert-Check ((Get-HttpResponse $third.Port '/integrity').integrity_check -eq 'ok') 'SQLite integrity failed.'
    $null = Invoke-Docker -Arguments @('kill', '--signal', 'SIGTERM', $third.Name)
    Wait-ContainerExit $third.Name $true
    Add-Passed 'SQLite rollback and integrity after forced shutdown'
    $checkReport.status = 'passed'
} catch {
    $checkReport.error = $_.Exception.Message
    Write-Host "[FAIL] $($_.Exception.Message)"
} finally {
    if ($null -ne $httpClient) { $httpClient.Dispose() }
    $capturedLogs = @{}
    $cleanupErrors = New-Object 'System.Collections.Generic.List[string]'
    foreach ($containerName in $containers) {
        try {
            $inspection = Invoke-Docker -Arguments @('container', 'inspect', $containerName) -AllowFailure
            if ($inspection.Code -ne 0 -and $inspection.Err -match 'No such') { continue }
            Assert-Check ($inspection.Code -eq 0) "Cannot inspect owned container: $($inspection.Err)"
            $containerInfo = @($inspection.Out | ConvertFrom-Json)[0]
            Assert-Check ($containerInfo.Config.Labels.$ownerLabel -eq $owner) 'Refusing to remove a container with a different owner.'
            if ($checkReport.status -ne 'passed') {
                $logs = Invoke-Docker -Arguments @('logs', '--tail', '100', $containerName) -AllowFailure
                $capturedLogs[$containerName] = @{ stdout = $logs.Out; stderr = $logs.Err; state = $containerInfo.State | Select-Object Running, ExitCode, OOMKilled, Error }
            }
            $null = Invoke-Docker -Arguments @('container', 'rm', '--force', $containerName)
        } catch { $cleanupErrors.Add($_.Exception.Message) }
    }
    foreach ($volume in $volumes) {
        try {
            $inspection = Invoke-Docker -Arguments @('volume', 'inspect', $volume) -AllowFailure
            if ($inspection.Code -ne 0 -and $inspection.Err -match 'No such') { continue }
            Assert-Check ($inspection.Code -eq 0) "Cannot inspect owned volume: $($inspection.Err)"
            $volumeInfo = @($inspection.Out | ConvertFrom-Json)[0]
            Assert-Check ($volumeInfo.Labels.$ownerLabel -eq $owner) 'Refusing to remove a volume with a different owner.'
            $null = Invoke-Docker -Arguments @('volume', 'rm', $volume)
        } catch { $cleanupErrors.Add($_.Exception.Message) }
    }
    if ($capturedLogs.Count -gt 0) { $checkReport.container_logs = $capturedLogs }
    if ($cleanupErrors.Count -gt 0) {
        $checkReport.status = 'failed'
        $checkReport.cleanup_errors = @($cleanupErrors)
        Write-Host "[FAIL] Owned resource cleanup failed: $($cleanupErrors -join '; ')"
    }
    if ($Report) {
        try {
            $reportPath = [IO.Path]::GetFullPath($Report)
            $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($reportPath))
            [IO.File]::WriteAllText($reportPath, ($checkReport | ConvertTo-Json -Depth 30) + [Environment]::NewLine, (New-Object Text.UTF8Encoding($false)))
        } catch {
            $checkReport.status = 'failed'
            Write-Host "[FAIL] Cannot write report: $($_.Exception.Message)"
        }
    }
}
if ($checkReport.status -eq 'passed') { exit 0 }
exit 1
