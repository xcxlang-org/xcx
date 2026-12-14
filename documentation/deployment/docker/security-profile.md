# Security profile

The manual Compose example applies these visible settings. The runtime image
alone does not apply Compose's filesystem restrictions, resource budgets,
mounts, logging or port publication.

| Setting | Value |
| --- | --- |
| Runtime user/group | `10001:10001` |
| Root filesystem | Read-only |
| Linux capabilities | All dropped |
| Privilege escalation | `no-new-privileges` |
| Seccomp | Docker default profile |
| Process handling | Docker init enabled; XCX receives SIGTERM |
| Temporary storage | `/tmp`, 64 MiB, `noexec,nosuid,nodev`, mode 1777 |
| Memory and total memory/swap allowance | 512 MiB each; additional swap disabled |
| CPU budget | 1 CPU |
| PID/thread budget | 256 |
| Logs | Local driver, 10 MiB per file, 3 files |
| Automatic restart | Disabled |
| Published interface | Host `127.0.0.1` |

The [exported Compose profile](../export/bundle-format.md#compose-profile)
uses these defaults with the validated declared settings. Choose budgets for
the actual application and verify their enforcement on the intended engine.
CPU quota does not set the XCX worker count; threads consume the PID budget.

## JIT and resource enforcement

JIT remains enabled. A `noexec` tmpfs is separate from anonymous executable
memory used by the JIT. Do not weaken seccomp, grant privileges or switch off
JIT to conceal a failing runtime check.

The XCX watchdog and the container ceiling measure different things. Linux's
watchdog observes process peak resident memory; cgroup memory includes other
container charges. The kernel can terminate a container at its ceiling before
the watchdog reports a failure. Inspect `State.OOMKilled`, exit status and logs.
The generator does not derive or disable `XCX_MAX_RAM_MB` from container quotas.

## Boundaries

The profile does not request privileged mode, extra capabilities, host
network/namespaces, devices, Docker socket access or an unconfined seccomp
profile. Host configuration and operator edits can change these protections.
Containers share the host kernel; this profile does not make arbitrary
untrusted application code safe to execute.

Only declared data mounts and bounded temporary storage are writable.
Ownership or permission failures are reported, not repaired with root or
world-writable directories. See [data and shutdown](data-and-shutdown.md).

Application authentication, request validation, CORS policy, state management,
secret access and TLS/proxy trust remain explicit application/operator duties.
Environment values and container inspection are not a confidential secret
store. Logs and rendered Compose configuration may expose configuration;
avoid logging secrets or complete requests automatically.

Verify the real profile with [runtime qualification](qualification.md).
References: [Compose services](https://docs.docker.com/reference/compose-file/services/),
[resource limits](https://docs.docker.com/engine/containers/resource_constraints/),
[default seccomp](https://docs.docker.com/engine/security/seccomp/).
