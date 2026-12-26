# Production OpenBao configuration (MPL-2.0): persistent Raft storage + internal TLS.
# Generate internal CA & server cert via ./scripts/init-openbao-prod.sh before starting prod.
# NOTE: OpenBao 2.x removed mlock; do not add legacy mlock directives.
ui = false

listener "tcp" {
  address         = "0.0.0.0:8200"
  tls_cert_file   = "/openbao/certs/server.crt"
  tls_key_file    = "/openbao/certs/server.key"
  tls_min_version = "tls12"
}

storage "raft" {
  path    = "/openbao/data"
  node_id = "openbao-1"
}

api_addr     = "https://openbao:8200"
cluster_addr = "https://openbao:8201"
