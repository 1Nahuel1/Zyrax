import type { DetectedGame, HookState, Profile } from "./api";

export function normalizeExe(exe: string | null | undefined): string {
  if (!exe) return "";
  const trimmed = exe.trim().replace(/^["']+|["']+$/g, "");
  if (!trimmed) return "";
  const base = trimmed.split(/[\\/]/).pop() ?? "";
  return base.trim().toLowerCase();
}

export function profileMatchesGame(
  profile: Pick<Profile, "gameExe">,
  game: Pick<DetectedGame, "exe">
): boolean {
  const bound = normalizeExe(profile.gameExe);
  return bound.length > 0 && bound === normalizeExe(game.exe);
}

export interface ProfileGameMatch {
  game: DetectedGame;
  profile: Profile;
}

/// Profile bound to a game, preferring the active profile when more than one
/// profile matches the same executable.
export function profileForGame(
  profiles: Profile[],
  activeProfileId: string | null,
  game: DetectedGame
): Profile | null {
  const matches = profiles.filter((profile) => profileMatchesGame(profile, game));
  return matches.find((profile) => profile.id === activeProfileId) ?? matches[0] ?? null;
}

/// Best (game, profile) pair among the running games: the active profile wins
/// when it matches, otherwise the first game with a bound profile.
export function findProfileMatch(
  profiles: Profile[],
  activeProfileId: string | null,
  games: DetectedGame[]
): ProfileGameMatch | null {
  const matches: ProfileGameMatch[] = [];
  for (const game of games) {
    const profile = profileForGame(profiles, activeProfileId, game);
    if (profile) matches.push({ game, profile });
  }
  return matches.find((match) => match.profile.id === activeProfileId) ?? matches[0] ?? null;
}

/// Normalize a user-typed profile name: trim surrounding whitespace and cap
/// the length. An empty result means the caller should reject the rename.
export function cleanProfileName(value: string, maxLength = 48): string {
  return value.trim().slice(0, Math.max(1, maxLength));
}

/// Overlay flag the UI must display and toggle. While a game is attached the
/// runtime is the source of truth (the hotkey can change it without a profile
/// save); otherwise the persisted profile value is used.
export function liveOverlayEnabled(
  runtimeState: HookState,
  runtimeEnabled: boolean,
  profileEnabled: boolean
): boolean {
  return runtimeState === "active" ? runtimeEnabled : profileEnabled;
}

/// True when the live layer stats card should be polled: only while a game is
/// attached and the settings view (where the card lives) is visible.
export function shouldPollLiveStats(runtimeState: HookState, view: string): boolean {
  return runtimeState === "active" && view === "settings";
}

/// True when a scan should attach the matching game immediately instead of
/// only selecting it. Never steals an attachment from another game.
export function shouldAutoAttachOnScan(enabled: boolean, runtimeState: HookState): boolean {
  return enabled && runtimeState !== "active" && runtimeState !== "attaching";
}

/// True when a newly launched game should be attached automatically. The
/// caller already filters to new PIDs with a bound profile; an active or
/// attaching session must never be stolen.
export function shouldAutoAttachOnLaunch(
  enabled: boolean,
  runtimeState: HookState,
  hasMatch: boolean
): boolean {
  return enabled && hasMatch && runtimeState !== "active" && runtimeState !== "attaching";
}

/// True when a hotkey overlay toggle must be written back to the active
/// profile. The idle/failed runtime status is not a source of truth for the
/// overlay preference, so it must never overwrite the profile.
export function shouldSyncOverlayProfile(
  runtimeState: HookState,
  profileEnabled: boolean,
  runtimeEnabled: boolean
): boolean {
  return runtimeState === "active" && profileEnabled !== runtimeEnabled;
}

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export function escapeAttr(value: string): string {
  return escapeHtml(value);
}
