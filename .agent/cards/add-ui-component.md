# Micro-Card: Add a UI Component or View
1. Reuse primitives in `ui/src/components/ui/` first (`Button`, `Card`, `Table`, `Dialog`, `Tabs`, `Alert`, `Badge`, `Input`, `Switch`, `Progress`).
2. If missing, check `https://github.com/shadcn-ui/ui`, then `https://allshadcn.com/` before custom code.
3. Use semantic CSS classes (`bg-background`, `text-foreground`, `text-muted-foreground`) — never hardcode hex colors.
4. Verify inside Docker: `make ui-check`.
