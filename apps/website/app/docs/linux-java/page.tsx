import type { Metadata } from "next";
import Link from "next/link";
import { ArrowLeft } from "lucide-react";
import { SiteFooter } from "@/components/site-footer";
import { SiteHeader } from "@/components/site-header";

const CHECK_COMMAND = `ls "$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")/lib/libawt_xawt.so"`;

const installCommands = [
  ["Fedora", "sudo dnf install java-25-openjdk"],
  ["Debian and Ubuntu", "sudo apt install openjdk-25-jre"],
  ["Arch Linux", "sudo pacman -S jre25-openjdk"],
] as const;

const troubleshooting = [
  [
    "The warning is still there after installing",
    "The launcher may be using a different Java. The warning names the path it checked. Choose the full Java under Launcher Settings → Java, or in the instance's own Java settings if it has an override.",
  ],
  [
    "The game crashes without a warning",
    "Run echo $DISPLAY in a terminal. If it prints nothing, Java has no X11 display to open a window on. On Wayland, install or enable XWayland, then log in again.",
  ],
  [
    "You start Java through a wrapper script",
    "The launcher cannot see which Java a script runs, so it shows no warning. Run the check above against the Java the script starts.",
  ],
  ["It still crashes", "Open the instance's Logs tab, choose Copy crash, and include the copied text when you ask for help."],
] as const;

export const metadata: Metadata = {
  title: "Fix headless Java on Linux - Industrialis Launcher",
  description: "Fix GT New Horizons startup crashes on Linux caused by a headless Java package without window libraries.",
};

function Command({ children }: { children: string }) {
  return (
    <pre className="mt-3 overflow-x-auto border border-border bg-background px-4 py-3 font-mono text-xs leading-relaxed text-foreground sm:text-sm">
      <code>{children}</code>
    </pre>
  );
}

export default function LinuxJavaGuidePage() {
  return (
    <>
      <SiteHeader />
      <main className="mx-auto max-w-5xl px-6 py-14 sm:py-20">
        <Link href="/" className="inline-flex items-center gap-1.5 text-sm text-muted-foreground transition-colors hover:text-foreground">
          <ArrowLeft className="size-4" /> Back to Industrialis
        </Link>

        <div className="mt-8 max-w-3xl">
          <p className="font-mono text-xs uppercase tracking-widest text-accent">Linux Java guide</p>
          <h1 className="mt-3 text-3xl font-semibold tracking-tight sm:text-4xl">Fix headless Java on Linux.</h1>
          <p className="mt-4 text-base leading-relaxed text-muted-foreground">
            Many Linux distributions offer a smaller Java package with <code className="text-foreground">-headless</code> in its name. It cannot open desktop
            windows. Some mods, such as Opis in GT New Horizons, open one while loading, so the game can crash during startup.
          </p>
          <p className="mt-3 text-base leading-relaxed text-muted-foreground">
            Installing the full package fixes it. Launcher versions after 0.9.0 also show a{" "}
            <strong className="font-medium text-foreground">Headless Java</strong> warning in the Logs tab of the instance.
          </p>
        </div>

        <section className="mt-14">
          <h2 className="text-2xl font-semibold tracking-tight">Install the full Java</h2>
          <p className="mt-3 max-w-3xl text-sm leading-relaxed text-muted-foreground">
            These commands install Java 25. If you use another version, change the number to match. Run{" "}
            <code className="whitespace-nowrap text-foreground">java -version</code> to see which one you have.
          </p>
          <div className="mt-6 divide-y divide-border rounded-xl border border-border bg-card/50">
            {installCommands.map(([distribution, command]) => (
              <article key={distribution} className="p-5">
                <h3 className="text-sm font-medium">{distribution}</h3>
                <Command>{command}</Command>
              </article>
            ))}
          </div>
          <p className="mt-4 max-w-3xl text-sm leading-relaxed text-muted-foreground">
            Launch the instance again. The warning disappears once the launcher finds the window libraries.
          </p>
        </section>

        <section className="mt-14">
          <h2 className="text-2xl font-semibold tracking-tight">Check it yourself</h2>
          <p className="mt-3 max-w-3xl text-sm leading-relaxed text-muted-foreground">
            This looks for the window library in your system Java, for Java 9 and newer. If it prints a path, you have the full Java. If it says{" "}
            <span className="text-foreground">No such file or directory</span>, your Java is headless.
          </p>
          <Command>{CHECK_COMMAND}</Command>
        </section>

        <section className="mt-14">
          <h2 className="text-2xl font-semibold tracking-tight">Troubleshooting</h2>
          <div className="mt-5 divide-y divide-border rounded-xl border border-border bg-card/50">
            {troubleshooting.map(([problem, resolution]) => (
              <article key={problem} className="p-5">
                <h3 className="text-sm font-medium">{problem}</h3>
                <p className="mt-1 text-sm leading-relaxed text-muted-foreground">{resolution}</p>
              </article>
            ))}
          </div>
        </section>
      </main>
      <SiteFooter />
    </>
  );
}
