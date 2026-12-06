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
sign_identity=${QTCLEAN_SIGN_IDENTITY:-}
signing_keychain=

local_identity() {
  local name='QtClean Local Signing'
  local keychain="$HOME/Library/Keychains/qtclean-signing.keychain-db"
  local secret="$HOME/Library/Application Support/QtClean/signing.pass"
  if [[ ! -f "$keychain" || ! -s "$secret" ]]; then
    local work
    work=$(mktemp -d) || return 1
    (
      set -e
      umask 077
      mkdir -p "$(dirname "$secret")"
      /usr/bin/openssl rand -hex 24 > "$secret"
      printf '%s\n' '[req]' 'distinguished_name = dn' 'x509_extensions = ext' 'prompt = no' \
        '[dn]' "CN = $name" '[ext]' 'basicConstraints = critical,CA:false' \
        'keyUsage = critical,digitalSignature' 'extendedKeyUsage = critical,codeSigning' \
        > "$work/cert.conf"
      # The system LibreSSL writes a PKCS#12 that `security import` reads; OpenSSL 3 does not.
      /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/cert.conf" \
        -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
      /usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -name "$name" \
        -out "$work/identity.p12" -passout pass:qtclean
      [[ ! -f "$keychain" ]] || security delete-keychain "$keychain"
      security create-keychain -p "$(cat "$secret")" "$keychain"
      security set-keychain-settings "$keychain"
      security unlock-keychain -p "$(cat "$secret")" "$keychain"
      security import "$work/identity.p12" -k "$keychain" -P qtclean -T /usr/bin/codesign >/dev/null
      # Lets codesign use the key without a dialog on every build.
      security set-key-partition-list -S apple-tool:,apple:,codesign: -s \
        -k "$(cat "$secret")" "$keychain" >/dev/null
    )
    local made=$?
    rm -rf "$work"
    [[ $made -eq 0 ]] || return 1
  fi
  security unlock-keychain -p "$(cat "$secret")" "$keychain" || return 1
  sign_identity=$(security find-identity -p codesigning "$keychain" |
    awk -v name="\"$name\"" 'index($0, name) { print $2; exit }')
  [[ -n "$sign_identity" ]] || return 1
  signing_keychain=$keychain
}

if [[ -z "$sign_identity" ]]; then
  if [[ -n "${CI:-}" ]] || ! local_identity; then
    [[ -n "${CI:-}" ]] || echo 'No local signing identity: the build is signed ad hoc.' >&2
    sign_identity=-
    signing_keychain=
  fi
fi

# codesign finds an identity only in the user's keychain search list. The signing keychain
# joins the list for the build and leaves it afterwards.
keychains_before=()
restore_keychains() {
  [[ ${#keychains_before[@]} -eq 0 ]] || security list-keychains -d user -s "${keychains_before[@]}"
}
if [[ -n "$signing_keychain" ]]; then
  while IFS= read -r line; do
    line=${line#"${line%%[![:space:]]*}"}
    line=${line#\"}
    keychains_before+=("${line%\"}")
  done < <(security list-keychains -d user)
  trap restore_keychains EXIT
  security list-keychains -d user -s "$signing_keychain" "${keychains_before[@]}"
fi
