import { ExternalLink } from "lucide-react";
import Link from "next/link";

const GITHUB_URL = "https://github.com/SergioJuniorCE/industrialis-launcher";

export function SiteFooter() {
  return (
    <footer className="border-t border-border py-8">
      <div className="mx-auto flex max-w-7xl flex-col items-start justify-between gap-4 px-5 text-sm text-muted-foreground sm:flex-row sm:items-center sm:px-8">
        <p>Industrialis - unofficial GT New Horizons launcher</p>
        <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
          <Link href="/docs/cloud-backups" className="transition-colors hover:text-foreground">
            Cloud backup guide
          </Link>
          <Link href="/docs/linux-java" className="transition-colors hover:text-foreground">
            Linux Java guide
          </Link>
          <a href={GITHUB_URL} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1.5 transition-colors hover:text-foreground">
            <ExternalLink className="size-3.5" />
            View on GitHub
          </a>
          <p className="font-mono text-[11px]">Not affiliated with GTNH or Mojang</p>
        </div>
      </div>
    </footer>
  );
}
