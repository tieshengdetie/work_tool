#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "此脚本仅用于 macOS。" >&2
  exit 1
fi

CERT_NAME="${1:-WorkTool Local Signing}"
KEYCHAIN="${HOME}/Library/Keychains/login.keychain-db"

if security find-identity -v -p codesigning 2>/dev/null | grep -Fq "\"${CERT_NAME}\""; then
  echo "[worktool] 钥匙串中已存在有效的代码签名证书: ${CERT_NAME}"
  echo "[worktool] 现在可以直接运行 npm run dist:mac，打包脚本会自动使用该证书签名。"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

CONF_FILE="${TMP_DIR}/cert.cnf"
KEY_FILE="${TMP_DIR}/key.pem"
CERT_FILE="${TMP_DIR}/cert.pem"
P12_FILE="${TMP_DIR}/cert.p12"
PASS="$(openssl rand -hex 16)"

cat > "${CONF_FILE}" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no

[dn]
CN = ${CERT_NAME}

[ext]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF

echo "[worktool] 正在生成本地自签名代码签名证书: ${CERT_NAME} ..."
openssl req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes \
  -keyout "${KEY_FILE}" \
  -out "${CERT_FILE}" \
  -config "${CONF_FILE}" >/dev/null 2>&1

if ! openssl pkcs12 -export -legacy -inkey "${KEY_FILE}" -in "${CERT_FILE}" -out "${P12_FILE}" -passout "pass:${PASS}" >/dev/null 2>&1; then
  openssl pkcs12 -export -inkey "${KEY_FILE}" -in "${CERT_FILE}" -out "${P12_FILE}" -passout "pass:${PASS}" >/dev/null 2>&1
fi

echo "[worktool] 正在导入证书到登录钥匙串 (${KEYCHAIN})..."
security import "${P12_FILE}" -k "${KEYCHAIN}" -f pkcs12 -P "${PASS}" -T /usr/bin/codesign -T /usr/bin/security >/dev/null

echo "[worktool] 正在为证书设置代码签名信任（系统可能会弹出密码或触控 ID 确认）..."
security add-trusted-cert -r trustRoot -p codeSign -k "${KEYCHAIN}" "${CERT_FILE}"

echo ""
echo "[worktool] 校验当前可用的代码签名身份："
security find-identity -v -p codesigning

cat <<EOF

[worktool] 本地签名证书配置完成！
后续步骤：
  1. 运行 npm run dist:mac 重新打包并安装 WorkTool.app（脚本会自动使用 "${CERT_NAME}" 签名）。
  2. 如果之前授权过旧的 ad-hoc 版本，先重置一次旧录屏授权再重新授权：
       tccutil reset ScreenCapture com.worktool.desktop
  3. 之后再重新编译覆盖安装 WorkTool.app 时，录屏/辅助功能/输入监控权限将持续保留。
EOF
