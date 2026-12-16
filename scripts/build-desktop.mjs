import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";

const argv = process.argv.slice(2).filter((arg) => arg !== "--");

if (argv.includes("--help") || argv.includes("-h")) {
  console.log(`Usage: pnpm build:desktop [-- --updater] [--arch <value>] [--app-only] [--notarize]

Builds the desktop installer for the current operating system:
  macOS   universal (default), native, arm64, or x64 (.app and .dmg)
  Windows native x64 or ARM64 (.msi)
  Linux   native architecture (.AppImage, .deb and .rpm)

Options:
  --updater       also create Tauri updater artifacts (release CI only)
  --arch <value>  target architecture:
                    macOS: universal (default), native, arm64, or x64 (or MACOS_RELEASE_ARCH)
                    Windows: x64 (default) or arm64 (or WINDOWS_RELEASE_ARCH)
  --app-only      macOS only: build .app without creating a .dmg
  --notarize      notarize on macOS using an explicitly configured Keychain profile

macOS signs only when APPLE_SIGNING_IDENTITY is explicitly set.
Notarization additionally requires APPLE_TEAM_ID and NOTARY_KEYCHAIN_PROFILE.
`);
  process.exit(0);
}

function optionValue(name) {
  const inline = argv.find((arg) => arg.startsWith(`${name}=`));
  if (inline) return inline.slice(name.length + 1);

  const index = argv.indexOf(name);
  return index >= 0 ? argv[index + 1] : undefined;
}

function run(command, args, env = process.env) {
  console.log(`> ${command} ${args.join(" ")}`);
  const result = spawnSync(command, args, {
    cwd: process.cwd(),
    env,
    shell: process.platform === "win32",
    stdio: "inherit",
  });

  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

const pnpm = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
const createUpdaterArtifacts = argv.includes("--updater");
const notarize = argv.includes("--notarize");
const appOnly = argv.includes("--app-only");
const tauriArgs = ["tauri", "build"];
const signingIdentity = process.env.APPLE_SIGNING_IDENTITY || undefined;

if (notarize && process.platform !== "darwin") {
  throw new Error("--notarize is supported only on macOS");
}
if (appOnly && process.platform !== "darwin") {
  throw new Error("--app-only is supported only on macOS");
}
if (appOnly && notarize) {
  throw new Error("--app-only cannot be combined with --notarize");
}
if (notarize) {
  for (const key of [
    "APPLE_SIGNING_IDENTITY",
    "APPLE_TEAM_ID",
    "NOTARY_KEYCHAIN_PROFILE",
  ]) {
    const value = process.env[key];
    if (!value || value !== value.trim() || /[\r\n]/.test(value)) {
      throw new Error(
        `${key} must be explicitly configured without surrounding whitespace for notarization`,
      );
    }
  }
  if (!/^[A-Z0-9]{10}$/.test(process.env.APPLE_TEAM_ID)) {
    throw new Error(
      "APPLE_TEAM_ID must be a ten-character Apple developer team identifier",
    );
  }
}
if (
  process.platform === "darwin" &&
  signingIdentity &&
  (signingIdentity !== signingIdentity.trim() ||
    !signingIdentity.startsWith("Developer ID Application: ") ||
    /[\r\n]/.test(signingIdentity))
) {
  throw new Error(
    "APPLE_SIGNING_IDENTITY must be a Developer ID Application identity without surrounding whitespace",
  );
}

function resolveMacosTarget(requestedArch) {
  const normalized = requestedArch === "native" ? process.arch : requestedArch;
  switch (normalized) {
    case "universal":
      return {
        rustTargets: ["aarch64-apple-darwin", "x86_64-apple-darwin"],
        tauriTarget: "universal-apple-darwin",
        dmgArch: "universal",
      };
    case "arm64":
    case "aarch64":
      return {
        rustTargets: ["aarch64-apple-darwin"],
        tauriTarget: "aarch64-apple-darwin",
        dmgArch: "aarch64",
      };
    case "x64":
    case "x86_64":
      return {
        rustTargets: ["x86_64-apple-darwin"],
        tauriTarget: "x86_64-apple-darwin",
        dmgArch: "x64",
      };
    default:
      throw new Error(`Unsupported macOS architecture: ${requestedArch}`);
  }
}

let macosTarget;

switch (process.platform) {
  case "darwin": {
    const requestedArch =
      optionValue("--arch") ?? process.env.MACOS_RELEASE_ARCH ?? "universal";
    macosTarget = resolveMacosTarget(requestedArch);
    if (notarize && macosTarget.tauriTarget !== "universal-apple-darwin") {
      throw new Error(
        "--notarize currently requires the universal macOS architecture",
      );
    }
    run("rustup", ["target", "add", ...macosTarget.rustTargets]);
    tauriArgs.push(
      "--target",
      macosTarget.tauriTarget,
      "--bundles",
      appOnly ? "app" : "app,dmg",
    );
    if (!signingIdentity) tauriArgs.push("--no-sign");
    break;
  }

  case "win32": {
    const arch =
      optionValue("--arch") ?? process.env.WINDOWS_RELEASE_ARCH ?? "x64";
    if (arch === "arm64") {
      run("rustup", ["target", "add", "aarch64-pc-windows-msvc"]);
      tauriArgs.push("--target", "aarch64-pc-windows-msvc");
    } else if (arch !== "x64" && arch !== "x86_64") {
      throw new Error(`Unsupported Windows architecture: ${arch}`);
    }
    tauriArgs.push("--bundles", "msi");
    break;
  }

  case "linux":
    tauriArgs.push("--bundles", "appimage,deb,rpm");
    break;

  default:
    throw new Error(`Unsupported operating system: ${process.platform}`);
}

if (!createUpdaterArtifacts) {
  tauriArgs.push("--config", "src-tauri/tauri.no-updater.conf.json");
}

const buildEnv = { ...process.env };
if (process.platform === "darwin" && signingIdentity) {
  buildEnv.APPLE_SIGNING_IDENTITY = signingIdentity;
} else if (process.platform === "darwin") {
  delete buildEnv.APPLE_SIGNING_IDENTITY;
}
if (process.platform === "darwin") {
  // Notarization is a separate, profile-based step; never let Tauri infer it.
  for (const key of [
    "APPLE_ID",
    "APPLE_PASSWORD",
    "APPLE_API_KEY",
    "APPLE_API_KEY_PATH",
    "APPLE_API_ISSUER",
    "APPLE_NOTARIZATION_KEYCHAIN_PROFILE",
    "NOTARY_KEYCHAIN_PROFILE",
  ]) {
    delete buildEnv[key];
  }
}
run(pnpm, tauriArgs, buildEnv);

if (process.platform === "darwin" && signingIdentity) {
  const version = JSON.parse(readFileSync("package.json", "utf8")).version;
  const bundle = `src-tauri/target/${macosTarget.tauriTarget}/release/bundle`;
  const app = `${bundle}/macos/Vary AI.app`;
  const dmg = `${bundle}/dmg/Vary AI_${version}_${macosTarget.dmgArch}.dmg`;
  run("codesign", ["--verify", "--deep", "--strict", "--verbose=2", app]);
  const signature = spawnSync("codesign", ["-dv", "--verbose=4", app], {
    encoding: "utf8",
  });
  if (
    signature.status !== 0 ||
    !signature.stderr.split(/\r?\n/).includes(`Authority=${signingIdentity}`)
  ) {
    throw new Error(
      "App was not signed with the selected Developer ID identity",
    );
  }
  if (!appOnly && !notarize) {
    run("codesign", ["--force", "--sign", signingIdentity, "--timestamp", dmg]);
    run("codesign", ["--verify", "--verbose=2", dmg]);
    run("hdiutil", ["verify", dmg]);
    console.log(`Signed build ready: ${dmg}`);
  } else if (appOnly) {
    console.log(`Signed app ready: ${app}`);
  }
} else if (process.platform === "darwin" && !signingIdentity) {
  console.warn(
    "Development packages built with --no-sign; no Developer ID identity was selected.",
  );
}

if (notarize) run("bash", ["scripts/notarize-macos.sh"]);
