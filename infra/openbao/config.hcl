# OpenBao production-reference configuration (MPL-2.0).
# Local compose runs `-dev` mode; switch to this config with Raft storage and TLS for staging/prod.
ui = false
disable_mlock = false

listener "tcp" {
  address     = "0.0.0.0:8200"
  tls_disable = 1
}

storage "raft" {
  path    = "/openbao/data"
  node_id = "openbao-1"
}

api_addr     = "http://openbao:8200"
cluster_addr = "http://openbao:8201"
