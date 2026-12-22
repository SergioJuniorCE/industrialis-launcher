// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { SWRConfig } from "swr";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GtnhServer } from "@industrialis/server-contracts";
import FleetConsole from "./FleetConsole.js";
import ServerManagementDialog from "./ServerManagementDialog.js";

function server(id: string, changes: Partial<GtnhServer> = {}): GtnhServer {
  return {
    id,
    name: id,
    version: "2.8.4",
    image: "example/gtnh:2.8.4",
    port: 25565,
    memoryMb: 6144,
    status: "running",
    containerId: `${id}-container`,
    volumeName: `${id}-data`,
    createdAt: new Date(0).toISOString(),
    ...changes,
  };
}

const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { "content-type": "application/json" } });

let root: Root;
let container: HTMLDivElement;

beforeEach(() => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.unstubAllGlobals();
});

async function render(element: React.ReactNode) {
  await act(async () => root.render(<SWRConfig value={{ provider: () => new Map() }}>{element}</SWRConfig>));
  await settle();
}

const settle = () => act(async () => new Promise<void>((resolve) => setTimeout(resolve, 20)));

function button(text: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((candidate) => candidate.textContent?.trim() === text);
  if (!found) throw new Error(`No button ${text}`);
  return found;
}

async function click(element: HTMLElement) {
  await act(async () => element.click());
  await settle();
}

describe("overlapping requests", () => {
  it("keeps the buttons of each server locked until its own request finishes", async () => {
    const finish = new Map<string, () => void>();
    const requests: string[] = [];
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      if (init?.method === "POST") {
        requests.push(url);
        await new Promise<void>((resolve) => finish.set(url, resolve));
        return json({});
      }
      return json(url.endsWith("/servers") ? [server("alpha"), server("beta")] : []);
    });
    await render(<FleetConsole />);
    const restart = () => [...container.querySelectorAll<HTMLButtonElement>('button[aria-label="Restart"]')];
    const locked = () => restart().map(({ disabled }) => disabled);

    await click(restart()[0]!);
    await click(restart()[1]!);
    expect(locked()).toEqual([true, true]);
    await click(restart()[0]!);
    expect(requests).toHaveLength(2);

    await act(async () => finish.get(requests[1]!)!());
    await settle();
    expect(locked()).toEqual([true, false]);
    await act(async () => finish.get(requests[0]!)!());
    await settle();
    expect(locked()).toEqual([false, false]);
  });

  it("shows a file opened while another one is being saved", async () => {
    let finishSave!: () => void;
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      if (init?.method === "PUT") {
        await new Promise<void>((resolve) => (finishSave = resolve));
        return new Response(null, { status: 204 });
      }
      if (url.endsWith("/files")) return json(["config/x.cfg", "config/y.cfg"]);
      const path = new URL(url, "http://localhost").searchParams.get("path");
      return json({ path, content: `contents of ${path}` });
    });
    await render(
      <ServerManagementDialog
        server={server("alpha", { status: "stopped" })}
        versions={[]}
        versionsLoading={false}
        versionsError={null}
        onClose={() => undefined}
        onUpdated={() => undefined}
      />,
    );
    await click(button("Config files"));
    await click(button("config/x.cfg"));
    await click(button("Save file"));
    await click(button("config/y.cfg"));
    await act(async () => finishSave());
    await settle();

    const editor = container.querySelector("textarea")!;
    expect(editor.value).toBe("contents of config/y.cfg");
    expect(editor.readOnly).toBe(false);
    expect(button("Save file").disabled).toBe(false);
  });

  it("shows why a server is in an error state", async () => {
    vi.stubGlobal("fetch", async (url: string) =>
      json(url.endsWith("/servers") ? [server("alpha", { status: "error", error: "Update failed and the previous server could not be restored" })] : []),
    );
    await render(<FleetConsole />);
    expect(container.querySelector('article [role="alert"]')?.textContent).toContain("could not be restored");
  });
});
