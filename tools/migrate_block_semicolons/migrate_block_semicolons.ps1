# XCX 5.0a migration: remove decorative block semicolons (Windows-native,
# no installation required — PowerShell 5.1 is built into Windows).
#
# Migrates *.xcx sources. Semantics are identical to the POSIX sh variant
# in this directory; both were validated against a shared conformance
# battery (cross-implementation byte identity, no-code-loss self-check).
# Rules, applied only outside string literals and comments:
#     then;  -> then      do;  -> do      else;  -> else      end;  -> end
#     };     -> }
# Statement semicolons are untouched. Lines whose code contains
# `return { ... }` or `x = { ... };` keep their `;` (statement terminator).
# Occurrences inside strings/comments and spaced variants are flagged in
# the report, never rewritten.
#
# Comment handling mirrors the compiler lexer (src/frontend/lexer/trivia.rs):
# `---` opens a comment; when only whitespace follows to end of line it
# opens a multi-line comment terminated by `*---`, unless another own-line
# `---` or EOF comes first - then the opener behaves as a single-line
# comment.
#
# Usage:
#   powershell -NoProfile -File tools\migrate_block_semicolons\migrate_block_semicolons.ps1 -Roots DIR [DIR ...] [-Apply]
# Without -Apply: dry run (nothing is written).

param(
    [Parameter(Mandatory = $true)][string[]]$Roots,
    [switch]$Apply
)

$ErrorActionPreference = 'Stop'
$script:ChangedFiles = 0
$script:TotalKw = 0
$script:TotalBrace = 0
$script:Flags = New-Object System.Collections.Generic.List[string]
$SkipDirs = @('target', '.git', 'temp', 'temp_backup', 'lib_backup', 'programs_backup')

function Test-WordChar([char]$c) {
    return (($c -ge 'a' -and $c -le 'z') -or ($c -ge 'A' -and $c -le 'Z') -or
            ($c -ge '0' -and $c -le '9') -or ($c -eq '_'))
}

function Add-Flag([string]$file, [int]$line, [string]$tag, [string]$text) {
    $script:Flags.Add(("{0}:{1} [{2}] {3}" -f $file, $line, $tag, $text.Trim())) | Out-Null
}

function Test-OnlySemicolonsRemoved([string]$old, [string]$new) {
    # the output must be exactly the input minus removed `;` characters -
    # verified before every write so the tool can never drop code
    $j = 0
    for ($i = 0; $i -lt $old.Length; $i++) {
        $c = $old[$i]
        if ($j -lt $new.Length -and $new[$j] -eq $c) { $j++ }
        elseif ($c -eq ';') { continue }
        else { return $false }
    }
    return ($j -eq $new.Length)
}

function Convert-File([string]$path) {
    $bytes = [System.IO.File]::ReadAllBytes($path)
    $hasBom = ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    # keep the BOM as bytes on write, not as a duplicated character
    if ($hasBom -and $text.Length -gt 0 -and $text[0] -eq [char]0xFEFF) { $text = $text.Substring(1) }
    $chars = $text.ToCharArray()
    $n = $chars.Length
    $sb = New-Object System.Text.StringBuilder
    $i = 0
    $lineNo = 1
    $kw = 0
    $br = 0

    while ($i -lt $n) {
        $lineStart = $i
        $lineEnd = $i
        while ($lineEnd -lt $n -and $chars[$lineEnd] -ne "`n") { $lineEnd++ }
        $hasNl = ($lineEnd -lt $n)
        $codeEnd = $lineEnd
        $srcLine = $text.Substring($lineStart, $codeEnd - $lineStart)

        # segmentize the line: CODE / STRING / COMMENT; a multi-line comment
        # opener rewrites the cursor ($jumpPos) past the whole comment
        $segments = New-Object System.Collections.Generic.List[object]
        $segStart = $i
        $p = $i
        $jumpPos = -1
        while ($p -lt $codeEnd) {
            $c = $chars[$p]
            if ($c -eq '"') {
                if ($p -gt $segStart) { $segments.Add(@{ Type = 'CODE'; Start = $segStart; End = $p }) | Out-Null }
                $q = $p + 1
                $closed = $false
                while ($q -lt $codeEnd) {
                    if ($chars[$q] -eq '\') { $q += 2; continue }
                    if ($chars[$q] -eq '"') { $closed = $true; break }
                    $q++
                }
                if (-not $closed) {
                    throw ("{0}:{1}: unterminated string literal" -f $path, $lineNo)
                }
                $segments.Add(@{ Type = 'STRING'; Start = $p; End = $q + 1 }) | Out-Null
                $p = $q + 1
                $segStart = $p
            }
            elseif ($p + 2 -lt $n -and $chars[$p] -eq '-' -and $chars[$p+1] -eq '-' -and $chars[$p+2] -eq '-') {
                if ($p -gt $segStart) { $segments.Add(@{ Type = 'CODE'; Start = $segStart; End = $p }) | Out-Null }
                $restWs = $true
                for ($k = $p + 3; $k -lt $codeEnd; $k++) {
                    if ($chars[$k] -ne ' ' -and $chars[$k] -ne "`t" -and $chars[$k] -ne "`r") { $restWs = $false; break }
                }
                if (-not $restWs) {
                    $segments.Add(@{ Type = 'COMMENT'; Start = $p; End = $codeEnd }) | Out-Null
                    $p = $codeEnd
                } else {
                    # lookahead: first `*---` vs first own-line `---` (raw
                    # text, exactly like the lexer's terminator scan)
                    $k = $p + 3
                    $multiEnd = -1
                    while ($k -lt $n) {
                        if ($k + 3 -lt $n -and $chars[$k] -eq '*' -and $chars[$k+1] -eq '-' -and $chars[$k+2] -eq '-' -and $chars[$k+3] -eq '-') { $multiEnd = $k; break }
                        if ($k + 2 -lt $n -and $chars[$k] -eq '-' -and $chars[$k+1] -eq '-' -and $chars[$k+2] -eq '-') {
                            $ws = $true
                            for ($m2 = $k + 3; $m2 -lt $n -and $chars[$m2] -ne "`n"; $m2++) {
                                if ($chars[$m2] -ne ' ' -and $chars[$m2] -ne "`t" -and $chars[$m2] -ne "`r") { $ws = $false; break }
                            }
                            if ($ws) { break }
                            $k += 3
                        } else { $k++ }
                    }
                    $segments.Add(@{ Type = 'COMMENT'; Start = $p; End = $codeEnd }) | Out-Null
                    if ($multiEnd -ge 0) { $jumpPos = $multiEnd + 4 }
                    $p = $codeEnd
                }
            }
            else { $p++ }
        }
        if ($p -gt $segStart -and ($segments.Count -eq 0 -or $segments[$segments.Count - 1].End -lt $p)) {
            $segments.Add(@{ Type = 'CODE'; Start = $segStart; End = $p }) | Out-Null
        }

        # line-level code text drives the brace decision (same as Python)
        $lineCode = New-Object System.Text.StringBuilder
        foreach ($s in $segments) {
            if ($s.Type -eq 'CODE') { $lineCode.Append($text.Substring($s.Start, $s.End - $s.Start)) | Out-Null }
        }
        $codeText = $lineCode.ToString()
        $braceKeep = $codeText.Contains('};') -and
                     (($codeText -match 'return[ \t]*\{') -or ($codeText -match '=\s*\{.*\}\s*;\s*$'))
        if ($codeText -match '=\s*\{\s*$') {
            Add-Flag $path $lineNo 'multi-line assigned brace literal - review its closer manually' $srcLine
        }

        # rebuild the line
        $kwHere = 0
        $brHere = 0
        $lineOut = New-Object System.Text.StringBuilder
        foreach ($s in $segments) {
            $segText = $text.Substring($s.Start, $s.End - $s.Start)
            if ($s.Type -eq 'CODE') {
                $work = $segText
                if (-not $braceKeep -and $work.Contains('};')) {
                    $brHere += [regex]::Matches($work, '\};').Count
                    $work = $work.Replace('};', '}')
                }
                # keyword rule: count boundary-passing matches first (a
                # MatchEvaluator cannot reliably touch locals), then replace
                # boundary is conservative: any non-ASCII char before the
                # keyword blocks it (matches the Python tool's unicode \b)
                $kwCnt = 0
                foreach ($m3 in [regex]::Matches($work, '(then|do|else|end);')) {
                    $pp = $m3.Index
                    if ($pp -eq 0) { $kwCnt++ }
                    else {
                        $pc = $work[$pp - 1]
                        if ((Test-WordChar $pc) -eq $false -and ([int]$pc -le 127)) { $kwCnt++ }
                    }
                }
                if ($kwCnt -gt 0) {
                    $work = [regex]::Replace($work, '(then|do|else|end);', {
                        param($m)
                        $pp = $m.Index
                        if ($pp -eq 0) { return $m.Groups[1].Value }
                        $pc = $work[$pp - 1]
                        if ((Test-WordChar $pc) -or ([int]$pc -gt 127)) { return $m.Value }
                        return $m.Groups[1].Value
                    })
                }
                $kwHere += $kwCnt
                foreach ($m2 in [regex]::Matches($work, '\b(?:then|do|else|end)[ \t]+;')) {
                    Add-Flag $path $lineNo 'spaced keyword-;' $srcLine
                }
                foreach ($m2 in [regex]::Matches($work, '\}[ \t]+;')) {
                    Add-Flag $path $lineNo 'spaced }-;' $srcLine
                }
                $lineOut.Append($work) | Out-Null
            } else {
                foreach ($m2 in [regex]::Matches($segText, '\b(?:then|do|else|end);|\};')) {
                    Add-Flag $path $lineNo ('inside ' + $s.Type.ToLower()) $srcLine
                }
                $lineOut.Append($segText) | Out-Null
            }
        }
        $kw += $kwHere
        $br += $brHere
        $sb.Append($lineOut.ToString()) | Out-Null

        if ($jumpPos -ge 0) {
            # multi-line comment: emit the raw continuation verbatim
            if ($jumpPos -gt $codeEnd) {
                $raw = $text.Substring($codeEnd, $jumpPos - $codeEnd)
                $sb.Append($raw) | Out-Null
                foreach ($m2 in [regex]::Matches($raw, '\b(?:then|do|else|end);|\};')) {
                    Add-Flag $path $lineNo 'inside comment' $srcLine
                }
                for ($k = $codeEnd; $k -lt $jumpPos; $k++) { if ($chars[$k] -eq "`n") { $lineNo++ } }
            }
            $i = $jumpPos
        } else {
            $i = $codeEnd
            if ($hasNl) { $sb.Append("`n") | Out-Null; $i++ ; $lineNo++ }
        }
    }

    $new = $sb.ToString()
    if (-not (Test-OnlySemicolonsRemoved $text $new)) {
        throw ("{0}: self-check failed (output is not the input minus semicolons) - file NOT written" -f $path)
    }
    if ($kw -gt 0 -or $br -gt 0) {
        Write-Output ("{0}  keyword:{1} brace:{2}" -f $path, $kw, $br)
        $script:TotalKw += $kw
        $script:TotalBrace += $br
    }
    if ($new -ne $text) {
        $script:ChangedFiles++
        if ($Apply) { [System.IO.File]::WriteAllText($path, $new, (New-Object System.Text.UTF8Encoding($hasBom))) }
    }
}

$files = @()
foreach ($root in $Roots) {
    if (Test-Path $root -PathType Leaf) {
        if ([IO.Path]::GetExtension($root) -eq '.xcx') { $files += (Resolve-Path $root).Path }
        continue
    }
    if (-not (Test-Path $root)) { Write-Output ("root not found: {0}" -f $root); continue }
    # exclusions apply to directory segments BELOW the root (like the
    # Python tool's os.walk prune), never to the root's own path
    $rootFull = (Resolve-Path $root).Path.TrimEnd('\') + '\'
    $all = @(Get-ChildItem -LiteralPath $rootFull -Recurse -Filter '*.xcx' -File | ForEach-Object { $_.FullName } | Sort-Object)
    foreach ($f in $all) {
        $rel = $f.Substring($rootFull.Length)
        $segs = $rel.Split('\')
        $skip = $false
        for ($s = 0; $s -lt $segs.Length - 1; $s++) {
            if ($SkipDirs -contains $segs[$s]) { $skip = $true; break }
        }
        if (-not $skip) { $files += $f }
    }
}

if ($files.Count -eq 0) { Write-Output 'no .xcx files found'; exit 1 }
Write-Output ("mode: {0}" -f ($(if ($Apply) { 'APPLY' } else { 'DRY RUN' })))
foreach ($f in $files) { Convert-File $f }
Write-Output ("files changed: {0}  keyword: {1}  brace: {2}  flags: {3}" -f $script:ChangedFiles, $script:TotalKw, $script:TotalBrace, $script:Flags.Count)
$script:Flags | ForEach-Object { Write-Output $_ }
exit 0
