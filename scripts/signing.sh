# Sourced by the macOS build. Sets `sign_identity` and, for the local identity, `signing_keychain`.
#
# macOS remembers privacy grants (Full Disk Access, Downloads, other apps' data) by the code
# signature. An ad hoc signature changes with every build, so each rebuild was a new app that
# had to ask again. A self-signed certificate that stays on this Mac gives every build the
# same designated requirement.
#
# QTCLEAN_SIGN_IDENTITY chooses another identity from your keychains, or "-" for ad hoc.
# Without it, CI builds are ad hoc and local builds use a certificate created here in its own
# keychain, apart from the login keychain. Any failure falls back to ad hoc.
#
# The keychain has an empty password. Its file is readable by its owner alone, and a password
# kept in a file next to it would protect the key from nobody else.
sign_identity=${QTCLEAN_SIGN_IDENTITY:-}
signing_keychain=
signing_name='QtClean Local Signing'

signing_identity_in() {
  security find-identity -p codesigning "$1" 2>/dev/null |
    awk -v name="\"$signing_name\"" 'index($0, name) { print $2; exit }'
}

# Every step is chained: this runs inside a condition, where `set -e` does not stop a
# sequence, and a half-made keychain must not look finished.
create_signing_keychain() {
  local keychain=$1 work made
  work=$(mktemp -d) || return 1
  printf '%s\n' '[req]' 'distinguished_name = dn' 'x509_extensions = ext' 'prompt = no' \
    '[dn]' "CN = $signing_name" '[ext]' 'basicConstraints = critical,CA:false' \
    'keyUsage = critical,digitalSignature' 'extendedKeyUsage = critical,codeSigning' \
    > "$work/cert.conf" &&
    # The system LibreSSL writes a PKCS#12 that `security import` reads; OpenSSL 3 does not.
    /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/cert.conf" \
      -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null &&
    /usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
      -name "$signing_name" -out "$work/identity.p12" -passout pass:qtclean &&
    { [[ ! -e "$keychain" ]] || security delete-keychain "$keychain"; } &&
    security create-keychain -p '' "$keychain" &&
    security set-keychain-settings "$keychain" &&
    security unlock-keychain -p '' "$keychain" &&
    security import "$work/identity.p12" -k "$keychain" -P qtclean -T /usr/bin/codesign >/dev/null &&
    # Lets codesign use the key without a dialog on every build.
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k '' "$keychain" >/dev/null
  made=$?
  rm -rf "$work"
  [[ $made -eq 0 ]] || rm -f "$keychain"
  return $made
}

local_identity() {
  local keychain="$HOME/Library/Keychains/qtclean-signing.keychain-db" attempt
  # A keychain that does not open or holds no identity is made anew, once.
  for attempt in 1 2; do
    if [[ -f "$keychain" ]] && security unlock-keychain -p '' "$keychain" 2>/dev/null; then
      sign_identity=$(signing_identity_in "$keychain")
      if [[ -n "$sign_identity" ]]; then
        signing_keychain=$keychain
        return 0
      fi
    fi
    create_signing_keychain "$keychain" || return 1
  done
  return 1
}

if [[ -z "$sign_identity" ]]; then
  if [[ -n "${CI:-}" ]] || ! local_identity; then
    [[ -n "${CI:-}" ]] || echo 'No local signing identity: the build is signed ad hoc.' >&2
    sign_identity=-
    signing_keychain=
  fi
fi

# codesign finds an identity only in the user's keychain search list. The signing keychain
# joins the list for the build and leaves it afterwards. One build at a time does this: a
# second one would take the keychain for a part of the user's own list, or remove it while
# the first is still signing.
keychains_before=()
signing_lock="${TMPDIR:-/tmp}/qtclean-signing.lock"
restore_keychains() {
  security list-keychains -d user -s ${keychains_before[@]+"${keychains_before[@]}"}
  rmdir "$signing_lock" 2>/dev/null || true
}
if [[ -n "$signing_keychain" ]]; then
  signing_waited=0
  until mkdir "$signing_lock" 2>/dev/null; do
    sleep 0.2
    signing_waited=$((signing_waited + 1))
    # A lock left by a build that was killed gives way after a minute.
    [[ $signing_waited -lt 300 ]] || rmdir "$signing_lock" 2>/dev/null || true
  done
  while IFS= read -r line; do
    line=${line#"${line%%[![:space:]]*}"}
    line=${line#\"}
    line=${line%\"}
    [[ "$line" == "$signing_keychain" ]] || keychains_before+=("$line")
  done < <(security list-keychains -d user)
  trap restore_keychains EXIT
  security list-keychains -d user -s "$signing_keychain" ${keychains_before[@]+"${keychains_before[@]}"}
fi
