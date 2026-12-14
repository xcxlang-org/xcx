#!/usr/bin/env bash
set -Ee -o pipefail
umask 077

image=
target_platform=
report_path=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h)
            printf '%s\n' 'Usage: bash check_runtime.sh --image IMAGE --platform linux/amd64|linux/arm64 [--report FILE]'
            exit 0 ;;
        --image|--platform|--report)
            if [ "$#" -lt 2 ] || [ -z "$2" ]; then printf 'Missing value for %s\n' "$1" >&2; exit 2; fi
            case "$1" in
                --image) image=$2 ;;
                --platform) target_platform=$2 ;;
                --report) report_path=$2 ;;
            esac
            shift 2 ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
done
if [ -z "$image" ] || { [ "$target_platform" != linux/amd64 ] && [ "$target_platform" != linux/arm64 ]; }; then
    printf '%s\n' 'Image and a supported platform are required.' >&2
    exit 2
fi
for dependency in docker curl jq awk od mktemp; do
    if ! command -v "$dependency" >/dev/null 2>&1; then printf 'Required command is missing: %s\n' "$dependency" >&2; exit 1; fi
done

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
fixture="$script_dir/../../../tests/fixtures/docker/runtime.xcx"
owner_label=org.xcx.runtime-check
owner=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
work=$(mktemp -d "${TMPDIR:-/tmp}/xcx-runtime-check.XXXXXXXX")
printf '%s\n' "$owner" > "$work/owner"
containers=()
volumes=()
docker_out=
docker_err=
docker_code=0
image_id=
failure_message=
jq -n --arg platform "$target_platform" --arg image "$image" '{
    status: "failed", scope: "This Docker daemon\u0027s native Linux architecture only",
    platform: $platform, requested_image: $image, checker: "bash",
    shutdown_profile: {drain_ms: 2000, cancellation_ms: 5000, docker_stop_timeout_seconds: 10},
    checks: [], exits: []
}' > "$work/report.json"

fail() {
    failure_message=$1
    printf '[FAIL] %s\n' "$failure_message" >&2
    exit 1
}

update_report() {
    jq "$@" "$work/report.json" > "$work/report.next"
    mv -- "$work/report.next" "$work/report.json"
}

passed() {
    local check_name=$1
    local check_details=${2:-null}
    update_report --arg name "$check_name" --argjson details "$check_details" '.checks += [{name: $name, details: $details}]'
    printf '[PASS] %s\n' "$check_name"
}

docker_try() {
    local command_timeout=$1 command_pid command_started
    shift
    docker "$@" > "$work/docker.stdout" 2> "$work/docker.stderr" &
    command_pid=$!
    command_started=$SECONDS
    docker_code=0
    while kill -0 "$command_pid" 2>/dev/null; do
        if [ "$((SECONDS - command_started))" -ge "$command_timeout" ]; then
            kill "$command_pid" 2>/dev/null || true
            sleep 0.1
            kill -KILL "$command_pid" 2>/dev/null || true
            wait "$command_pid" 2>/dev/null || true
            docker_out=$(cat "$work/docker.stdout")
            docker_err="Docker command timed out: $1"
            docker_code=124
            return 124
        fi
        sleep 0.05
    done
    if wait "$command_pid"; then docker_code=0; else docker_code=$?; fi
    docker_out=$(cat "$work/docker.stdout")
    docker_err=$(cat "$work/docker.stderr")
    return "$docker_code"
}

docker_checked() {
    if docker_try "$@"; then return 0; fi
    fail "Docker $2 exited $docker_code: $docker_err"
}

inspect_resource() {
    docker_checked 30 "$1" inspect "$2"
    printf '%s\n' "$docker_out" > "$work/inspection.json"
    jq -e 'length == 1' "$work/inspection.json" >/dev/null || fail 'Expected exactly one inspected resource.'
}

http_request() {
    local request_port=$1 request_path=$2 request_name=$3 request_timeout=${4:-12} payload_file=${5:-}
    local status
    local curl_args=(--noproxy '*' --silent --show-error --fail --max-time "$request_timeout" --max-filesize 8192)
    if [ -n "$payload_file" ]; then curl_args+=(--header 'Content-Type: application/json' --data-binary "@$payload_file"); fi
    if ! status=$(curl "${curl_args[@]}" --output "$work/$request_name.body" --write-out '%{http_code}' "http://127.0.0.1:$request_port$request_path" 2> "$work/$request_name.error"); then return 1; fi
    [ "$status" = 200 ] && [ "$(wc -c < "$work/$request_name.body")" -le 8192 ] && jq -e 'type == "object"' "$work/$request_name.body" >/dev/null
}

start_request() {
    local request_port=$1 request_path=$2 request_name=$3
    curl --noproxy '*' --silent --show-error --fail --max-time 12 --max-filesize 8192 \
        --output "$work/$request_name.body" --write-out '%{http_code}' \
        "http://127.0.0.1:$request_port$request_path" > "$work/$request_name.status" 2> "$work/$request_name.error" &
    request_pid=$!
}

receive_request() {
    local request_process=$1 request_name=$2
    if ! wait "$request_process"; then return 1; fi
    [ "$(cat "$work/$request_name.status")" = 200 ] &&
        [ "$(wc -c < "$work/$request_name.body")" -le 8192 ] &&
        jq -e 'type == "object"' "$work/$request_name.body" >/dev/null
}

new_server() {
    local suffix=$1 volume_name=$2 started
    server_name="xcx-check-$owner-$suffix"
    containers+=("$server_name")
    docker_checked 30 create --name "$server_name" --label "$owner_label=$owner" \
        --pull never --platform "$target_platform" --init --read-only --cap-drop ALL \
        --security-opt no-new-privileges:true --memory 536870912 --memory-swap 536870912 \
        --cpus 1 --pids-limit 256 --ulimit core=0 --log-driver local --log-opt max-size=10m --log-opt max-file=3 \
        --tmpfs /tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777 \
        --mount "type=bind,source=$fixture,target=/app/runtime.xcx,readonly" \
        --mount "type=volume,source=$volume_name,target=/app/data" --publish 127.0.0.1::8080 \
        --stop-timeout 10 --env XCX_SHUTDOWN_GRACE_MS=2000 --env XCX_WATCHDOG_DEBUG=1 \
        "$image_id" runtime.xcx --threshold=1 --no-inline
    docker_checked 30 start "$server_name"
    inspect_resource container "$server_name"
    jq -e '.[0].NetworkSettings.Ports["8080/tcp"] | length == 1 and .[0].HostIp == "127.0.0.1"' "$work/inspection.json" >/dev/null || fail 'Port must use local IPv4 loopback.'
    server_port=$(jq -er '.[0].NetworkSettings.Ports["8080/tcp"][0].HostPort | tonumber' "$work/inspection.json")
    started=$SECONDS
    while :; do
        inspect_resource container "$server_name"
        jq -e '.[0].State.Running == true' "$work/inspection.json" >/dev/null || fail 'Container exited during startup.'
        if http_request "$server_port" /health ready 0.3 && jq -e '. == {ok: true}' "$work/ready.body" >/dev/null; then return; fi
        [ "$((SECONDS - started))" -lt 20 ] || fail 'HTTP server did not become ready.'
        sleep 0.05
    done
}

marker() {
    docker_try 30 exec "$1" test -f "/app/data/$2"
}

wait_container_exit() {
    local container_name=$1 expected_success=$2 exit_code
    docker_checked 9 wait "$container_name"
    exit_code=$docker_out
    case "$exit_code" in ''|*[!0-9]*) fail 'Invalid container exit status.' ;; esac
    if [ "$expected_success" = true ]; then [ "$exit_code" = 0 ] || fail "Unexpected container exit: $exit_code"
    else [ "$exit_code" != 0 ] || fail 'Forced work unexpectedly exited successfully.'; fi
    [ "$exit_code" != 137 ] || fail 'Container was killed instead of observing the XCX deadline.'
    inspect_resource container "$container_name"
    jq -e '.[0].State.OOMKilled == false' "$work/inspection.json" >/dev/null || fail 'Container exhausted its memory budget.'
    update_report --arg name "$container_name" --argjson code "$exit_code" '.exits += [{container: $name, code: $code}]'
}

verify_profile() {
    local container_name=$1
    inspect_resource container "$container_name"
    jq -e --arg image "$image_id" '.[0] | .Image == $image and .Config.User == "10001:10001" and
        (.HostConfig | .ReadonlyRootfs == true and .Init == true and .CapDrop == ["ALL"] and
        .Privileged == false and ((.CapAdd // []) | length == 0) and .Memory == 536870912 and
        .MemorySwap == 536870912 and .NanoCpus == 1000000000 and .PidsLimit == 256 and
        .LogConfig.Type == "local" and .LogConfig.Config["max-size"] == "10m" and .LogConfig.Config["max-file"] == "3" and
        any(.SecurityOpt[]?; startswith("no-new-privileges")) and all(.SecurityOpt[]?; contains("seccomp") | not))' \
        "$work/inspection.json" >/dev/null || fail 'Container security/resource profile mismatch.'
    docker_checked 30 exec "$container_name" sh -ec 'id -u; id -g; cat /proc/self/status; cat /proc/mounts'
    printf '%s\n' "$docker_out" > "$work/native-profile.txt"
    awk '
        NR == 1 {uid = ($0 == "10001")}
        NR == 2 {gid = ($0 == "10001")}
        $1 == "CapEff:" {caps = ($2 == "0000000000000000")}
        $1 == "NoNewPrivs:" {privs = ($2 == "1")}
        $1 == "Seccomp:" {seccomp = ($2 == "2")}
        $2 == "/" {root = (("," $4 ",") ~ /,ro,/)}
        $2 == "/tmp" && $3 == "tmpfs" {
            opts = "," $4 ","
            tmp = (opts ~ /,rw,/ && opts ~ /,noexec,/ && opts ~ /,nosuid,/ && opts ~ /,nodev,/)
        }
        END {exit !(uid && gid && caps && privs && seccomp && root && tmp)}
    ' "$work/native-profile.txt" || fail 'Native UID, capabilities, seccomp or filesystem restrictions mismatch.'
    docker_checked 30 exec "$container_name" sh -ec 'if touch /app/unexpected-write 2>/dev/null; then exit 1; fi; if touch /opt/xcx/unexpected-write 2>/dev/null; then exit 1; fi; touch /tmp/runtime-check; rm /tmp/runtime-check; cd /opt/xcx; sha256sum -c share/xcx/runtime.sha256'
    docker_checked 30 exec "$container_name" sh -ec 'for f in /sys/fs/cgroup/memory.max /sys/fs/cgroup/memory.swap.max /sys/fs/cgroup/cpu.max /sys/fs/cgroup/pids.max /sys/fs/cgroup/memory.peak /sys/fs/cgroup/pids.current /sys/fs/cgroup/pids.peak /sys/fs/cgroup/memory/memory.limit_in_bytes /sys/fs/cgroup/memory/memory.memsw.limit_in_bytes /sys/fs/cgroup/memory/memory.max_usage_in_bytes /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us /sys/fs/cgroup/pids/pids.max /sys/fs/cgroup/pids/pids.current; do if [ -r "$f" ]; then printf "%s=" "$f"; cat "$f"; fi; done'
    printf '%s\n' "$docker_out" | jq -Rn '[inputs | select(contains("=")) | split("=") | {key: .[0], value: .[1]}] | from_entries' > "$work/counters.json"
    jq -e '
        (.["/sys/fs/cgroup/memory.max"] // .["/sys/fs/cgroup/memory/memory.limit_in_bytes"]) == "536870912" and
        (if has("/sys/fs/cgroup/memory.swap.max") then .["/sys/fs/cgroup/memory.swap.max"] == "0"
         else .["/sys/fs/cgroup/memory/memory.memsw.limit_in_bytes"] == "536870912" end) and
        (.["/sys/fs/cgroup/pids.max"] // .["/sys/fs/cgroup/pids/pids.max"]) == "256" and
        ((if has("/sys/fs/cgroup/cpu.max") then .["/sys/fs/cgroup/cpu.max"] | split(" ")
          else [.["/sys/fs/cgroup/cpu/cpu.cfs_quota_us"], .["/sys/fs/cgroup/cpu/cpu.cfs_period_us"]] end) |
         length == 2 and .[0] == .[1] and (.[0] | test("^[1-9][0-9]*$")))
    ' "$work/counters.json" >/dev/null || fail 'Kernel memory, swap, CPU or PID limits mismatch.'
    update_report --slurpfile counters "$work/counters.json" '.resource_counters = $counters[0]'
    passed 'native UID, capabilities, seccomp, filesystem and resource limits'
    docker_checked 30 exec "$container_name" sh -ec 'for p in /proc/[0-9]*; do if [ "$(readlink "$p/exe" 2>/dev/null)" = /opt/xcx/bin/xcx ]; then cat "$p/maps"; printf "\nXCX_STATUS\n"; cat "$p/status"; exit 0; fi; done; exit 1'
    printf '%s\n' "$docker_out" > "$work/process.txt"
    awk '$0 == "XCX_STATUS" {found=1; next} !found && $2 ~ /x/ && (NF == 5 || $6 ~ /^\[anon/) {print}' "$work/process.txt" > "$work/jit-maps.txt"
    [ -s "$work/jit-maps.txt" ] || fail 'XCX has no anonymous executable JIT mapping after warmup.'
    jq -Rn '[inputs | select(test("^(Threads|VmHWM|VmRSS|VmPeak|VmSize):")) | capture("^(?<key>[^:]+):[[:space:]]*(?<value>.*)$")] | from_entries' "$work/process.txt" > "$work/process-counters.json"
    update_report --slurpfile counters "$work/process-counters.json" '.process_counters = $counters[0]'
    passed 'executable JIT memory under the restricted profile' "$(jq -Rs 'split("\n") | map(select(length > 0))' "$work/jit-maps.txt")"
}

finish() {
    local result=$? resource_kind resource_name index cleanup_failed=0
    trap - EXIT ERR INT TERM
    set +e
    if [ "$result" -ne 0 ]; then
        if [ -z "$failure_message" ]; then failure_message='Qualification interrupted or a command failed.'; fi
        update_report --arg error "$failure_message" '.status = "failed" | .error = $error'
    fi
    for index in $(jobs -pr); do
        kill "$index" 2>/dev/null
        sleep 0.1
        kill -KILL "$index" 2>/dev/null
        wait "$index" 2>/dev/null
    done
    for resource_kind in container volume; do
        local resources=()
        if [ "$resource_kind" = container ]; then resources=("${containers[@]}"); else resources=("${volumes[@]}"); fi
        for resource_name in "${resources[@]}"; do
            if ! docker_try 30 "$resource_kind" inspect "$resource_name"; then
                case "$docker_err" in *'No such'*) continue ;; esac
                cleanup_failed=1
                update_report --arg error "Cannot inspect owned $resource_kind $resource_name: $docker_err" '.cleanup_errors += [$error]'
                continue
            fi
            printf '%s\n' "$docker_out" > "$work/cleanup.json"
            if ! jq -e --arg label "$owner_label" --arg owner "$owner" --arg kind "$resource_kind" '.[0] | (if $kind == "container" then .Config.Labels else .Labels end)[$label] == $owner' "$work/cleanup.json" >/dev/null; then
                cleanup_failed=1
                update_report --arg error "Refusing to remove $resource_kind with a different owner: $resource_name" '.cleanup_errors += [$error]'
                continue
            fi
            if [ "$resource_kind" = container ] && [ "$result" -ne 0 ]; then
                docker_try 30 logs --tail 100 "$resource_name"
                update_report --arg name "$resource_name" --arg stdout "$docker_out" --arg stderr "$docker_err" --slurpfile info "$work/cleanup.json" '.container_logs[$name] = {stdout: $stdout, stderr: $stderr, state: ($info[0][0].State | {Running, ExitCode, OOMKilled, Error})}'
            fi
            local removal=("$resource_kind" rm)
            if [ "$resource_kind" = container ]; then removal+=(--force); fi
            if ! docker_try 30 "${removal[@]}" "$resource_name"; then
                cleanup_failed=1
                update_report --arg error "Cannot remove owned $resource_kind $resource_name: $docker_err" '.cleanup_errors += [$error]'
            fi
        done
    done
    if [ "$cleanup_failed" -ne 0 ]; then
        printf '%s\n' '[FAIL] Owned resource cleanup failed; inspect the report.' >&2
        update_report '.status = "failed"'
        result=1
    fi
    if [ -n "$report_path" ]; then
        if ! mkdir -p -- "$(dirname -- "$report_path")" || ! cp -- "$work/report.json" "$report_path"; then
            printf 'Cannot write report: %s\n' "$report_path" >&2
            result=1
        fi
    fi
    if [ -d "$work" ] && [ ! -L "$work" ] && [ "$(cat "$work/owner")" = "$owner" ]; then rm -rf -- "$work"; fi
    exit "$result"
}

trap finish EXIT
trap 'failure_message="Command failed at line $LINENO"; printf "[FAIL] %s\n" "$failure_message" >&2' ERR
trap 'failure_message="Qualification interrupted"; exit 130' INT
trap 'failure_message="Qualification terminated"; exit 143' TERM

[ -f "$fixture" ] || fail 'Missing runtime qualification fixture.'
fixture=$(cd -- "$(dirname -- "$fixture")" && printf '%s/%s' "$(pwd -P)" "$(basename -- "$fixture")")
case "$fixture" in *,*) fail 'Docker bind source cannot contain commas.' ;; esac
if [ -z "${DOCKER_CONTEXT:-}" ] && [ -n "${DOCKER_HOST:-}" ]; then
    case "$DOCKER_HOST" in unix://*|npipe://*) ;; *) fail 'Qualification requires a local Docker daemon.' ;; esac
fi
docker_checked 30 context inspect
printf '%s\n' "$docker_out" | jq -e '.[0].Endpoints.docker.Host | startswith("unix://") or startswith("npipe://")' >/dev/null || fail 'Qualification requires a local Docker context.'
docker_checked 30 version --format '{{json .}}'
printf '%s\n' "$docker_out" > "$work/version.json"
update_report --slurpfile version "$work/version.json" '.docker_versions = $version[0]'
docker_checked 30 compose version --short
update_report --arg version "$docker_out" '.compose_version = $version'
docker_checked 30 info --format '{{json .}}'
printf '%s\n' "$docker_out" > "$work/daemon.json"
native_system=$(uname -s)
native_machine=$(uname -m)
case "$native_system" in Linux|Darwin) ;; *) fail 'Use the PowerShell checker on Windows.' ;; esac
case "$native_machine" in x86_64|amd64) native_arch=amd64 ;; aarch64|arm64) native_arch=arm64 ;; *) fail 'Unsupported native architecture.' ;; esac
[ "$target_platform" = "linux/$native_arch" ] || fail 'CLI host must natively match the selected architecture.'
jq -e --arg arch "$native_arch" '.OSType == "linux" and
    (if .Architecture == "x86_64" then "amd64" elif .Architecture == "aarch64" then "arm64" else .Architecture end) == $arch and
    any(.SecurityOptions[]?; test("(^|,)name=seccomp(,|$)") and test("(^|,)profile=builtin(,|$)"))' "$work/daemon.json" >/dev/null || fail 'Daemon must match the native architecture and enable built-in seccomp.'
update_report --slurpfile daemon "$work/daemon.json" --arg os "$native_system" --arg machine "$native_machine" --arg arch "$native_arch" '.daemon = ($daemon[0] | {Architecture, OSType, OperatingSystem, KernelVersion, CgroupVersion, SecurityOptions}) | .client_host = {os: $os, machine: $machine, architecture: $arch}'
inspect_resource image "$image"
jq -e --arg arch "$native_arch" '.[0] | .Os == "linux" and .Architecture == $arch and .Config.Entrypoint == ["/opt/xcx/bin/xcx"] and .Config.WorkingDir == "/app" and .Config.StopSignal == "SIGTERM"' "$work/inspection.json" >/dev/null || fail 'Image platform or runtime contract mismatch.'
image_id=$(jq -er '.[0].Id' "$work/inspection.json")
update_report --slurpfile image "$work/inspection.json" '.image_id = $image[0][0].Id | .repo_digests = $image[0][0].RepoDigests | .image_labels = $image[0][0].Config.Labels'
passed 'local image identity and matching native Docker architecture'
volume_name="xcx-check-$owner-data"
volumes+=("$volume_name")
docker_checked 30 volume create --label "$owner_label=$owner" "$volume_name"
new_server drain "$volume_name"
first_name=$server_name
first_port=$server_port
verify_profile "$first_name"
started=$SECONDS
while :; do
    docker_checked 30 logs "$first_name"
    case "$docker_err" in *'metric=peak resident set'*) break ;; esac
    [ "$((SECONDS - started))" -lt 10 ] || fail 'Memory watchdog did not report its Linux metric.'
    sleep 0.05
done
printf '%s\n' '{"message":"quotes \" $value | Unicode: żółw","nested":{"value":7}}' > "$work/payload.json"
http_request "$first_port" /echo echo 12 "$work/payload.json" || fail 'HTTP JSON round trip failed.'
jq -e --slurpfile expected "$work/payload.json" '. == $expected[0]' "$work/echo.body" >/dev/null || fail 'HTTP JSON round trip changed data.'
http_request "$first_port" /count count && jq -e '. == {n: 0}' "$work/count.body" >/dev/null || fail 'New volume is not empty.'
start_request "$first_port" /first first
first_request=$request_pid
start_request "$first_port" /second second
second_request=$request_pid
started=$SECONDS
until marker "$first_name" first.started && marker "$first_name" second.started; do
    [ "$((SECONDS - started))" -lt 10 ] || fail 'Two workers did not enter their handlers.'
    sleep 0.05
done
shutdown_started=$SECONDS
docker_checked 30 kill --signal SIGTERM "$first_name"
started=$SECONDS
while http_request "$first_port" /health admission 0.2; do
    [ "$((SECONDS - started))" -lt 1 ] || fail 'HTTP admission remained open after SIGTERM.'
    sleep 0.05
done
inspect_resource container "$first_name"
jq -e '.[0].State.Running == true' "$work/inspection.json" >/dev/null || fail 'Admitted work was not drained.'
docker_checked 30 exec "$first_name" sh -ec 'printf release > /app/data/release'
if ! receive_request "$first_request" first || ! receive_request "$second_request" second; then fail 'Admitted requests did not complete.'; fi
jq -e '. == {drained: true}' "$work/first.body" >/dev/null && jq -e '. == {drained: true}' "$work/second.body" >/dev/null || fail 'Unexpected drained response.'
wait_container_exit "$first_name" true
docker_checked 30 logs "$first_name"
printf '%s\n' "$docker_out" | awk '$0 == "runtime-check-ready checksum=50050000" {found=1} END {exit !found}' || fail 'Arithmetic/library checksum is missing.'
passed 'JIT arithmetic and bundled library checksum' '{"checksum":50050000}'
passed 'two admitted workers drain and commit after SIGTERM' "{\"elapsed_seconds\":$((SECONDS - shutdown_started))}"
new_server rollback "$volume_name"
second_name=$server_name
second_port=$server_port
http_request "$second_port" /count count && jq -e '. == {n: 2}' "$work/count.body" >/dev/null || fail 'SQLite rows did not survive recreation.'
passed 'HTTP JSON and SQLite persistence across container recreation'
start_request "$second_port" /force force
force_request=$request_pid
started=$SECONDS
until marker "$second_name" forced.started; do
    [ "$((SECONDS - started))" -lt 10 ] || fail 'Uncommitted transaction did not start.'
    sleep 0.05
done
shutdown_started=$SECONDS
docker_checked 30 kill --signal SIGTERM "$second_name"
sleep 0.05
inspect_resource container "$second_name"
jq -e '.[0].State.Running == true' "$work/inspection.json" >/dev/null || fail 'Forced-work fixture exited inside its drain grace.'
wait_container_exit "$second_name" false
[ "$((SECONDS - shutdown_started))" -le 8 ] || fail 'XCX exceeded its shutdown budget and observation allowance.'
if receive_request "$force_request" force; then fail 'Cancelled transaction unexpectedly returned success.'; fi
[ "$(cat "$work/force.status")" != 200 ] || fail 'Cancelled transaction returned HTTP 200.'
passed 'forced work exits nonzero within the declared cancellation budget' "{\"elapsed_seconds\":$((SECONDS - shutdown_started))}"
new_server recovery "$volume_name"
http_request "$server_port" /count count && jq -e '. == {n: 2}' "$work/count.body" >/dev/null || fail 'Cancelled transaction was committed.'
http_request "$server_port" /integrity integrity && jq -e '. == {integrity_check: "ok"}' "$work/integrity.body" >/dev/null || fail 'SQLite integrity failed.'
docker_checked 30 kill --signal SIGTERM "$server_name"
wait_container_exit "$server_name" true
passed 'SQLite rollback and integrity after forced shutdown'
update_report '.status = "passed"'
