#!/bin/sh
# XCX 5.0a migration: remove decorative block semicolons (POSIX-native,
# no installation required — needs only sh, awk, find, sed, cmp; stock on
# Linux / macOS / FreeBSD and inside Git Bash).
#
# Migrates *.xcx sources. Semantics are identical to the PowerShell variant
# in this directory; both were validated against a shared conformance
# battery (cross-implementation byte identity, no-code-loss self-check).
# Implemented as one POSIX awk program.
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
# `---` or EOF comes first — then the opener behaves as a single-line
# comment.
#
# Usage:
#   sh tools/migrate_block_semicolons/migrate_block_semicolons.sh [--apply] ROOT [ROOT ...]
# Without --apply: dry run (nothing is written). Output: per-file change
# lines + `FLAG line [tag] text` entries on stderr.

set -u

APPLY=0
ROOTS=""
for a in "$@"; do
    case "$a" in
        --apply) APPLY=1 ;;
        *) ROOTS="$ROOTS $a" ;;
    esac
done
if [ -z "$ROOTS" ]; then
    echo "usage: $0 [--apply] ROOT [ROOT ...]" >&2
    exit 1
fi

AWKPROG='
function isword(s) {
    # conservative: bytes >= 0x80 (non-ASCII) also block the boundary
    return s ~ /[A-Za-z0-9_]/ || (length(s) == 1 && s >= HI8)
}
function flag(ln, tag, text) {
    printf "FLAG %d [%s] %s\n", ln, tag, text > "/dev/stderr"
    nfl++
}
function countsemi(s,   n, pos, prech) {
    n = 0; pos = 1
    while (match(substr(s, pos), /(then|do|else|end);|};/)) {
        prech = (pos + RSTART - 2 >= 1) ? substr(s, pos + RSTART - 2, 1) : ""
        if (prech == "" || prech !~ /[A-Za-z0-9_]/) n++
        pos = pos + RSTART + RLENGTH - 1
    }
    return n
}
function kwsubst(s,   out, rest, m, pre, prech) {
    out = ""; rest = s
    for (;;) {
        if (!match(rest, /(then|do|else|end);/)) { return out rest }
        m = RSTART
        pre = substr(rest, 1, m - 1)
        prech = (m == 1) ? "" : substr(rest, m - 1, 1)
        if (prech != "" && isword(prech)) {
            out = out substr(rest, 1, m + RLENGTH - 1)
            rest = substr(rest, m + RLENGTH)
        } else {
            out = out pre substr(rest, m, RLENGTH - 1)
            rest = substr(rest, m + RLENGTH)
            kwn++
        }
    }
}
function bracerule(s, ln,   keep) {
    if (index(s, "};") == 0) return s
    keep = (s ~ /return[ \t]*\{/) || (s ~ /=[ \t]*\{.*\}[ \t]*;[ \t\001]*$/)
    if (keep) { flag(ln, "brace-; KEPT (statement terminator)", s); return s }
    br += gsub(/};/, "}", s)
    return s
}
function codeline(s, ln) { return bracerule(kwsubst(s), ln) }
function verify_only(old, new,   i, j, oc, ok) {
    # the output must be exactly the input minus removed `;` characters —
    # verified before every write so the tool can never drop code
    i = 1; j = 1; ok = 1
    while (i <= length(old)) {
        oc = substr(old, i, 1)
        if (j <= length(new) && substr(new, j, 1) == oc) { j++ }
        else if (oc != ";") { ok = 0; break }
        i++
    }
    if (j <= length(new)) ok = 0
    return ok
}
function verify_bytes(o, n,   A, B, na, nb, i, j, ok) {
    # byte-level twin of verify_only (od -tu1 decimal byte lists); 59 = `;`
    sub(/^ /, "", o); sub(/ $/, "", o)
    sub(/^ /, "", n); sub(/ $/, "", n)
    na = split(o, A, " ")
    nb = split(n, B, " ")
    i = 1; j = 1; ok = 1
    while (i <= na) {
        if (j <= nb && A[i] == B[j]) { j++ }
        else if (A[i] + 0 != 59) { ok = 0; break }
        i++
    }
    if (j <= nb) ok = 0
    return ok
}
BEGIN {
    kwn = 0; br = 0; nfl = 0; err = 0
    split("then do else end", KWS, " ")
    HI8 = sprintf("%c", 128)
}
{ L[NR] = $0 }
END {
    i = 1
    while (i <= NR) {
        line = L[i]
        len = length(line)
        oline = ""
        p = 1
        linekeep = 0
        consumed = 0
        while (p <= len) {
            ch = substr(line, p, 1)
            if (ch == "\"") {
                q = p + 1
                closed = 0
                while (q <= len) {
                    c2 = substr(line, q, 1)
                    if (c2 == "\\") { q += 2; continue }
                    if (c2 == "\"") { closed = 1; break }
                    q++
                }
                if (!closed) {
                    printf "ERROR %s:%d: unterminated string literal\n", file, i > "/dev/stderr"
                    err = 1
                    break
                }
                seg = substr(line, p, q - p + 1)
                n = countsemi(seg)
                for (x = 0; x < n; x++) flag(i, "inside string", line)
                oline = oline seg
                p = q + 1
                continue
            }
            if (p + 2 <= len && substr(line, p, 3) == "---") {
                # code chars before p were already emitted inline; append
                # only the comment text itself
                rest = substr(line, p + 3)
                if (rest !~ /^[ \t\r\001]*$/) {
                    n = countsemi(substr(line, p))
                    for (x = 0; x < n; x++) flag(i, "inside comment", line)
                    oline = oline substr(line, p)
                    p = len + 1
                    continue
                }
                # own-line opener: lexer lookahead — first `*---` (multi)
                # vs first own-line `---` (single-line fallback)
                jj = i + 1
                term = 0
                tcol = 0
                found = 0
                while (jj <= NR && !found) {
                    t = L[jj]
                    c = 1
                    while (c <= length(t)) {
                        if (c + 3 <= length(t) && substr(t, c, 4) == "*---") { found = 1; term = jj; tcol = c; break }
                        if (c + 2 <= length(t) && substr(t, c, 3) == "---" && substr(t, c + 3) ~ /^[ \t\r\001]*$/) { found = 2; break }
                        c++
                    }
                    if (!found) jj++
                }
                n = countsemi(substr(line, p))
                for (x = 0; x < n; x++) flag(i, "inside comment", line)
                oline = oline substr(line, p)
                if (found == 1) {
                    out[++on] = oline
                    for (k = i + 1; k < jj; k++) {
                        n2 = countsemi(L[k])
                        for (x = 0; x < n2; x++) flag(k, "inside comment", L[k])
                        out[++on] = L[k]
                    }
                    head = substr(L[jj], 1, tcol + 3)
                    tail = substr(L[jj], tcol + 4)
                    n2 = countsemi(head tail)
                    for (x = 0; x < n2; x++) flag(jj, "inside comment", L[jj])
                    out[++on] = head codeline(tail, jj)
                    i = jj + 1
                    consumed = 1
                } else {
                    p = len + 1
                }
                break
            }
            matched = 0
            if (ch == "}" && p + 1 <= len && substr(line, p + 1, 1) == ";") {
                matched = 1
                if (linekeep) {
                    oline = oline "};"
                } else {
                    pre = substr(line, 1, p - 1) "};"
                    if (pre ~ /return[ \t]*\{/ || pre ~ /=[ \t]*\{.*\}[ \t]*;$/) {
                        linekeep = 1
                        flag(i, "brace-; KEPT (statement terminator)", line)
                        oline = oline "};"
                    } else {
                        br++
                        oline = oline "}"
                    }
                }
                p += 2
            }
            if (!matched) {
                hit = 0
                for (wi = 1; wi <= 4; wi++) {
                    w = KWS[wi]
                    if (substr(line, p, length(w)) == w) {
                        preok = (p == 1 || !isword(substr(line, p - 1, 1)))
                        nxt = substr(line, p + length(w), 1)
                        after = substr(line, p + length(w))
                        if (preok && nxt == ";") {
                            oline = oline w
                            p += length(w) + 1
                            kwn++
                            hit = 1
                        } else if (preok && after ~ /^[ \t]+;/) {
                            flag(i, "spaced keyword-;", line)
                        }
                        break
                    }
                }
                if (!hit) {
                    if (ch == "}" && substr(line, p) ~ /^\}[ \t]+;/) {
                        flag(i, "spaced }-;", line)
                    }
                    oline = oline ch
                    p++
                }
            }
        }
        if (err) break
        if (!consumed) {
            if (oline ~ /=[ \t]*\{[ \t\r\001]*$/) {
                flag(i, "multi-line assigned brace literal - review its closer manually", line)
            }
            out[++on] = oline
            i++
        }
    }
    if (err) exit 2
    old = ""
    for (x = 1; x <= NR; x++) { old = old L[x]; if (x < NR || trail) old = old "\n" }
    newstr = ""
    for (x = 1; x <= on; x++) { newstr = newstr out[x]; if (x < on || trail) newstr = newstr "\n" }
    if (!verify_only(old, newstr)) {
        printf "ERROR %s: self-check failed (output is not the input minus semicolons) - file NOT written\n", file > "/dev/stderr"
        exit 2
    }
    for (x = 1; x <= on; x++) {
        printf "%s", out[x] > tmp
        if (x < on || trail) printf "\n" > tmp
    }
    printf "REPORT keyword:%d brace:%d flags:%d\n", kwn, br, nfl > "/dev/stderr"
}
'
[ -n "${AWKPROG:-}" ] || exit 1

COUNT=0
CHANGED=0
FAILED=0
for root in $ROOTS; do
    for f in $(find "$root" -type d \( -name target -o -name .git -o -name temp \
                -o -name temp_backup -o -name lib_backup -o -name programs_backup \) -prune \
                -o -type f -name '*.xcx' -print 2>/dev/null | sort); do
        COUNT=$((COUNT + 1))
        TMP="$f.mig.$$"
        ERR="$f.mig.$$.err"
        SAVE="$f.mig.$$.orig"
        # awk string redirects treat backslashes as escapes, so the temp
        # paths handed to awk must use forward slashes even on Windows
        TMP=$(printf '%s' "$TMP" | tr '\\' '/')
        SAVE=$(printf '%s' "$SAVE" | tr '\\' '/')
        cp "$f" "$SAVE"
        if [ -n "$(tail -c 1 "$f")" ]; then TRAIL=0; else TRAIL=1; fi
        # some awk builds strip CR on text-mode reads, so CR bytes are
        # swapped to a SOH marker for the awk pass and swapped back after;
        # the byte-level check below catches anything this gets wrong and
        # rolls the file back
        tr '\r' '\001' < "$SAVE" | LC_ALL=C awk -v file="$f" -v trail="$TRAIL" -v tmp="$TMP" "$AWKPROG" 2> "$ERR"
        STATUS=$?
        if [ $STATUS -ne 0 ]; then
            cat "$ERR" >&2
            rm -f "$TMP" "$ERR" "$SAVE"
            echo "error in $f — file skipped, nothing written" >&2
            FAILED=1
            continue
        fi
        KWN=$(sed -n 's/.*keyword:\([0-9]*\).*/\1/p' "$ERR")
        BRN=$(sed -n 's/.*brace:\([0-9]*\).*/\1/p' "$ERR")
        sed -n 's/^FLAG /FLAG /p' "$ERR"
        if [ "$KWN" != "0" ] || [ "$BRN" != "0" ]; then
            CHANGED=$((CHANGED + 1))
            echo "$f  keyword:$KWN brace:$BRN"
            if [ "$APPLY" -eq 1 ]; then
                tr '\001' '\r' < "$TMP" > "$TMP.final"
                mv "$TMP.final" "$f"
                rm -f "$TMP"
                # byte-level guarantee: final file == original minus `;`
                ORIG=$(od -An -v -tu1 "$SAVE" | tr -s ' \n' ' ')
                NEWB=$(od -An -v -tu1 "$f" | tr -s ' \n' ' ')
                BYTE_RC=$(awk -v o="$ORIG" -v n="$NEWB" '
                    function verify_bytes(   A, B, na, nb, i, j, ok) {
                        sub(/^ /, "", o); sub(/ $/, "", o)
                        sub(/^ /, "", n); sub(/ $/, "", n)
                        na = split(o, A, " ")
                        nb = split(n, B, " ")
                        i = 1; j = 1; ok = 1
                        while (i <= na) {
                            if (j <= nb && A[i] == B[j]) { j++ }
                            else if (A[i] + 0 != 59) { ok = 0; break }
                            i++
                        }
                        if (j <= nb) ok = 0
                        return ok
                    }
                    BEGIN { exit (verify_bytes() ? 0 : 1) }
                ')
                BYTE_RC=$?
                if [ "$BYTE_RC" -ne 0 ]; then
                    mv "$SAVE" "$f"
                    echo "ERROR byte self-check failed for $f — original restored" >&2
                    FAILED=1
                else
                    rm -f "$SAVE"
                fi
            else
                rm -f "$TMP" "$SAVE"
            fi
        else
            rm -f "$TMP" "$SAVE"
        fi
        rm -f "$ERR"
    done
done
echo "files scanned: $COUNT  files changed: $CHANGED"
if [ "$FAILED" -ne 0 ]; then
    echo "completed with errors — affected files were left untouched" >&2
    exit 1
fi
exit 0
