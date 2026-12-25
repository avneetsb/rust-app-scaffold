# syntax=docker/dockerfile:1.7
FROM node:22-alpine AS builder
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY . .
RUN npm run build

FROM caddy:2-alpine AS runtime
ARG OCI_SOURCE="https://github.com/avneetsb/rust-app-scaffold"
LABEL org.opencontainers.image.source="${OCI_SOURCE}" \
      org.opencontainers.image.description="React 19 + shadcn/ui Console for Solo Autonomous Software Factory" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=builder /app/dist /srv
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --retries=5 \
  CMD ["wget", "-qO-", "http://127.0.0.1:8080/"]
