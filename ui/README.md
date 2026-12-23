# UI Console & Design System

Containerized React 19 + Vite + TypeScript + Tailwind CSS v4 frontend built on the **shadcn/ui** component system (`https://github.com/shadcn-ui/ui`, MIT License).

## Component Sourcing Policy
1. Always reuse existing primitives in `src/components/ui/`.
2. Add missing standard primitives from [shadcn/ui](https://github.com/shadcn-ui/ui).
3. Search [AllShadcn](https://allshadcn.com/) for extended/community components not included in base shadcn/ui.
4. Keep all UI dependencies 100% free open-source.

## Containerized Commands (Zero Host Node Required)
- Build image: `docker compose build ui`
- Typecheck / lint / build in container: `docker run --rm -v "$PWD/ui:/app" -w /app node:22-alpine sh -c "npm install && npm run typecheck && npm run lint && npm run build"`
