"use client";

import { useEffect, useState } from "react";
import { IconApple, IconLinux, IconWindows } from "@/components/landing/icons";

export type HeroBuild = {
  name: string;
  system: string;
  detail: string;
  format?: string;
  platform: string;
};

type Props = {
  builds: HeroBuild[];
  id?: string;
  /** `hero`: one white button for the visitor’s own system. `full`: primary white CTA + bordered links inside solid cobalt closing band. */
  variant?: "hero" | "full";
};

type UAData = {
  getHighEntropyValues?: (
    hints: string[],
  ) => Promise<{ architecture?: string }>;
};

async function detectMacPlatform(): Promise<string> {
  const uaData = (navigator as Navigator & { userAgentData?: UAData })
    .userAgentData;
  try {
    const { architecture } =
      (await uaData?.getHighEntropyValues?.(["architecture"])) ?? {};
    if (architecture === "x86") return "mac-x64";
    if (architecture === "arm") return "mac-arm64";
  } catch {
    // Fall through to the renderer check.
  }
  try {
    const gl = document.createElement("canvas").getContext("webgl");
    const info = gl?.getExtension("WEBGL_debug_renderer_info");
    const renderer = info
      ? String(gl?.getParameter(info.UNMASKED_RENDERER_WEBGL))
      : "";
    if (/Intel|AMD|Radeon|NVIDIA/i.test(renderer)) return "mac-x64";
  } catch {
    // No WebGL: keep the default.
  }
  return "mac-arm64";
}

async function detectPlatform(): Promise<string | null> {
  const ua = navigator.userAgent;
  if (/Android|iPhone|iPad/i.test(ua)) return null;
  if (/Windows/i.test(ua)) return "windows-x64";
  if (/Linux|X11/i.test(ua)) return "linux-x64";
  if (/Mac/i.test(ua)) return detectMacPlatform();
  return null;
}

function SystemIcon({ system }: { system: string }): React.ReactElement {
  if (system === "Windows") return <IconWindows />;
  if (system === "Linux") return <IconLinux />;
  return <IconApple />;
}

const href = (platform: string): string =>
  `/download/thanks?platform=${platform}&source=hero`;

export function HeroDownload({
  builds,
  id,
  variant = "full",
}: Props): React.ReactElement {
  const [primaryPlatform, setPrimaryPlatform] = useState(builds[0].platform);

  useEffect(() => {
    let live = true;
    void detectPlatform().then((detected) => {
      if (live && detected) setPrimaryPlatform(detected);
    });
    return () => {
      live = false;
    };
  }, []);

  const primary =
    builds.find((b) => b.platform === primaryPlatform) ?? builds[0];
  const others = builds.filter((b) => b !== primary);
  const label = `Download for ${primary.system === "macOS" ? "Mac" : primary.name}`;

  if (variant === "hero") {
    return (
      <div className="flex flex-col items-start" id={id}>
        <a
          className="landing-press inline-flex min-h-12 items-center gap-2.5 rounded-[var(--radius-control)] bg-white px-7 t-body font-semibold tracking-[-0.01em] text-[var(--text)] hover:bg-[#DCE6FF] [&_svg]:size-4"
          href={href(primary.platform)}
        >
          <SystemIcon system={primary.system} />
          {label}
        </a>
      </div>
    );
  }

  return (
    <div className="flex w-full flex-col items-start" id={id}>
      <div className="flex flex-wrap items-center gap-3">
        <a
          className="landing-press t-body inline-flex min-h-12 items-center gap-2.5 rounded-[var(--radius-control)] bg-white px-7 font-medium tracking-[-0.01em] text-[color:var(--dark-bg)] hover:bg-[var(--surface)] [&_svg]:size-4"
          href={href(primary.platform)}
        >
          <SystemIcon system={primary.system} />
          {label}
        </a>
        {others.map((build) => (
          <a
            key={build.platform}
            className="landing-press inline-flex min-h-12 items-center gap-2 rounded-[var(--radius-control)] border border-white/40 bg-transparent px-4 t-sm font-medium text-white hover:border-white hover:bg-white/10 [&_svg]:size-4"
            href={href(build.platform)}
            aria-label={`Download for ${build.name}`}
          >
            <SystemIcon system={build.system} />
            {build.name}
          </a>
        ))}
      </div>
      <p className="mt-4 t-sm text-[#DCE6FF]">
        {primary.detail}. Native desktop builds for macOS, Windows, and Linux.
      </p>
    </div>
  );
}
