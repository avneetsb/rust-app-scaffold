import { useState } from "react";
import { ExternalLink, Layers, Palette } from "lucide-react";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { Input, Textarea } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";

const TOKENS = [
  { name: "background", cls: "bg-background border" },
  { name: "primary", cls: "bg-primary" },
  { name: "secondary", cls: "bg-secondary border" },
  { name: "muted", cls: "bg-muted border" },
  { name: "accent", cls: "bg-accent border" },
  { name: "destructive", cls: "bg-destructive" },
  { name: "success", cls: "bg-success" },
  { name: "warning", cls: "bg-warning" },
];

export function DesignSystemView({
  dark,
  onToggleDark,
}: {
  dark: boolean;
  onToggleDark: (checked: boolean) => void;
}) {
  const [sampleSwitch, setSampleSwitch] = useState(true);
  const [progress, setProgress] = useState(68);

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Palette className="h-5 w-5" />
                shadcn/ui Design System &amp; Tokens
              </CardTitle>
              <CardDescription>
                Built on MIT-licensed shadcn/ui primitives (Radix UI + Tailwind CSS v4 + Lucide).
              </CardDescription>
            </div>
            <div className="flex items-center gap-2">
              <Label htmlFor="ds-dark-mode">Dark mode</Label>
              <Switch id="ds-dark-mode" checked={dark} onCheckedChange={onToggleDark} />
            </div>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            {TOKENS.map((t) => (
              <div key={t.name} className="space-y-1.5">
                <div className={`h-12 w-full rounded-md ${t.cls}`} />
                <p className="font-mono text-xs text-muted-foreground">--{t.name}</p>
              </div>
            ))}
          </div>
          <Separator />
          <div className="flex flex-wrap items-center gap-3">
            <a
              href="https://github.com/shadcn-ui/ui"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 text-sm font-medium underline underline-offset-4"
            >
              shadcn/ui Base Components
              <ExternalLink className="h-3.5 w-3.5" />
            </a>
            <a
              href="https://allshadcn.com/"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 text-sm font-medium underline underline-offset-4"
            >
              AllShadcn Registry (Extended Components)
              <ExternalLink className="h-3.5 w-3.5" />
            </a>
          </div>
        </CardContent>
      </Card>

      <div className="grid gap-6 md:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>Buttons &amp; Badges</CardTitle>
            <CardDescription>Semantic variants for primary actions and statuses.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="flex flex-wrap gap-2">
              <Button>Default</Button>
              <Button variant="secondary">Secondary</Button>
              <Button variant="outline">Outline</Button>
              <Button variant="ghost">Ghost</Button>
              <Button variant="destructive">Destructive</Button>
              <Button variant="link">Link</Button>
            </div>
            <div className="flex flex-wrap gap-2">
              <Badge>Default</Badge>
              <Badge variant="secondary">Secondary</Badge>
              <Badge variant="success">Healthy</Badge>
              <Badge variant="warning">Degraded</Badge>
              <Badge variant="destructive">Error</Badge>
              <Badge variant="outline">Outline</Badge>
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Forms, Switch &amp; Progress</CardTitle>
            <CardDescription>Accessible Radix UI-backed interactive controls.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="space-y-1.5">
              <Label htmlFor="ds-input">Input</Label>
              <Input id="ds-input" placeholder="acme-service" />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="ds-textarea">Textarea</Label>
              <Textarea id="ds-textarea" placeholder="Structured description..." />
            </div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Switch
                  id="ds-switch"
                  checked={sampleSwitch}
                  onCheckedChange={setSampleSwitch}
                />
                <Label htmlFor="ds-switch">Feature flag: {sampleSwitch ? "on" : "off"}</Label>
              </div>
              <Button
                size="sm"
                variant="outline"
                onClick={() => setProgress((p) => (p >= 100 ? 20 : p + 20))}
              >
                Step ({progress}%)
              </Button>
            </div>
            <Progress value={progress} />
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Alerts &amp; Skeletons</CardTitle>
            <CardDescription>Feedback banners and loading placeholders.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            <Alert variant="success">
              <AlertTitle>Pool Healthy</AlertTitle>
              <AlertDescription>All DB, Valkey, NATS, and OpenBao pools ready.</AlertDescription>
            </Alert>
            <Alert variant="destructive">
              <AlertTitle>Graceful Error Surface</AlertTitle>
              <AlertDescription>Internal details are redacted via ErrorBody.</AlertDescription>
            </Alert>
            <div className="space-y-2 pt-2">
              <Skeleton className="h-4 w-3/4" />
              <Skeleton className="h-4 w-1/2" />
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Layers className="h-4 w-4" />
              Overlays &amp; Component Extension Rule
            </CardTitle>
            <CardDescription>
              Check base shadcn/ui first, then search AllShadcn before writing custom primitives.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <Dialog>
              <DialogTrigger asChild>
                <Button variant="outline">Open Sample Dialog</Button>
              </DialogTrigger>
              <DialogContent>
                <DialogHeader>
                  <DialogTitle>Component Sourcing Policy</DialogTitle>
                  <DialogDescription>
                    1. Reuse existing components in <code>src/components/ui</code>.
                    <br />
                    2. Add missing base primitives from <code>github.com/shadcn-ui/ui</code>.
                    <br />
                    3. Discover extended components at <code>allshadcn.com</code>.
                  </DialogDescription>
                </DialogHeader>
              </DialogContent>
            </Dialog>
            <p className="text-xs text-muted-foreground">
              Typography scale: headings use tight tracking; IDs and metrics use monospace.
            </p>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
