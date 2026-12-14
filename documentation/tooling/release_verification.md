# Release verification

Use minisign to verify both checksum sheets. Then compare your downloaded
files with their SHA-256 and SHA-512 entries.

| File | Purpose |
| --- | --- |
| `checksums.sha256` | SHA-256 of each individual distribution file, coreutils format |
| `checksums.sha512` | SHA-512 of each individual distribution file, coreutils format |
| `checksums.sha256.minisig` | Signature over the SHA-256 sheet |
| `checksums.sha512.minisig` | Signature over the SHA-512 sheet |
| `xcx-release.minisign.pub` | Public key from the trusted XCX release channel |
| `xcx-release-v<version>.zip.sha256` / `.zip.sha512` | Separate digests of the combined release ZIP |

Confirm the public-key identity through a trusted channel independent of
the downloaded files.

## Verify a release

Download the distribution files, both sheets and both signatures, or extract
them from the combined release ZIP. Install [minisign](https://jedisct1.github.io/minisign/)
and verify both signatures with the trusted key.

```sh
minisign -Vm checksums.sha256 -p xcx-release.minisign.pub
minisign -Vm checksums.sha512 -p xcx-release.minisign.pub
```

After both signatures verify, check the file digests.

| OS | Command |
| --- | --- |
| Linux | `sha256sum -c checksums.sha256` and `sha512sum -c checksums.sha512` |
| macOS | `shasum -a 256 -c checksums.sha256` and `shasum -a 512 -c checksums.sha512` |
| FreeBSD | `shasum -a 256 -c checksums.sha256` / `shasum -a 512 -c checksums.sha512` if available; otherwise compare `sha256 <file>` / `sha512 <file>` per line |
| Windows PowerShell | `Get-FileHash <file> -Algorithm SHA256` / `Get-FileHash <file> -Algorithm SHA512`; compare the matching sheet line |

Checking a whole sheet requires every listed file. If downloading one
platform only, compare that file's digest with its signed sheet entry.
Use files whose signatures and digests verify.

Use the ZIP sidecars to check the downloaded archive itself. After extraction,
verify the individual files against the signed sheets.
