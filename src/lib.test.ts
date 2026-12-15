import { describe, it, expect } from "bun:test";
import type { DetectedGame, Profile } from "./api";
import {
  cleanProfileName,
  escapeHtml,
  escapeAttr,
  findProfileMatch,
  liveOverlayEnabled,
  normalizeExe,
  profileForGame,
  profileMatchesGame,
  shouldAutoAttachOnLaunch,
  shouldAutoAttachOnScan,
  shouldPollLiveStats,
  shouldSyncOverlayProfile,
} from "./lib";

function makeProfile(id: string, gameExe: string | null): Profile {
  return {
    id,
    name: id,
    gameExe,
    upscaler: "fsr",
    scaleFactor: 1.5,
    sharpness: 0.5,
    frameGeneration: false,
    frameGenMultiplier: 2,
    overlayEnabled: true,
    overlayShowFps: true,
    overlayShowScale: true,
    overlayPosition: "bottom-left",
    hotkeyToggle: "F11",
  };
}

function makeGame(pid: number, exe: string | null): DetectedGame {
  return { pid, name: `game-${pid}`, exe, launcher: null, source: "native" };
}

describe("escapeHtml", () => {
  it("escapes ampersand", () => {
    expect(escapeHtml("a & b")).toBe("a &amp; b");
  });

  it("escapes less-than", () => {
    expect(escapeHtml("<script>")).toBe("&lt;script&gt;");
  });

  it("escapes greater-than", () => {
    expect(escapeHtml("a > b")).toBe("a &gt; b");
  });

  it("escapes double quotes", () => {
    expect(escapeHtml('he said "hi"')).toBe('he said &quot;hi&quot;');
  });

  it("escapes single quotes", () => {
    expect(escapeHtml("it's")).toBe("it&#39;s");
  });

  it("escapes all characters combined", () => {
    expect(escapeHtml('<img src=x onerror=alert(1)>')).toBe(
      "&lt;img src=x onerror=alert(1)&gt;"
    );
  });

  it("escapes attribute injection attempt", () => {
    expect(escapeHtml('" onmouseover="alert(1)')).toBe(
      "&quot; onmouseover=&quot;alert(1)"
    );
  });

  it("leaves safe text unchanged", () => {
    expect(escapeHtml("Hello World 123")).toBe("Hello World 123");
  });

  it("handles empty string", () => {
    expect(escapeHtml("")).toBe("");
  });
});

describe("escapeAttr", () => {
  it("escapes same as escapeHtml", () => {
    const value = 'test"&<>';
    expect(escapeAttr(value)).toBe(escapeHtml(value));
  });

  it("escapes double quotes for attribute context", () => {
    expect(escapeAttr('value="x"')).toBe('value=&quot;x&quot;');
  });

  it("handles empty string", () => {
    expect(escapeAttr("")).toBe("");
  });
});

describe("normalizeExe", () => {
  it("normalizes a full path to basename lowercase", () => {
    expect(normalizeExe("C:\\Games\\MyGame.exe")).toBe("mygame.exe");
    expect(normalizeExe("/usr/games/my game.x86")).toBe("my game.x86");
  });

  it("strips surrounding quotes", () => {
    expect(normalizeExe('"MyGame.exe"')).toBe("mygame.exe");
    expect(normalizeExe("'MyGame.exe'")).toBe("mygame.exe");
  });

  it("returns empty for null/undefined/empty", () => {
    expect(normalizeExe(null)).toBe("");
    expect(normalizeExe(undefined)).toBe("");
    expect(normalizeExe("")).toBe("");
    expect(normalizeExe("   ")).toBe("");
  });
});

describe("profileMatchesGame", () => {
  it("returns true when gameExe matches game exe", () => {
    const profile = { gameExe: "game.exe" } as Parameters<
      typeof profileMatchesGame
    >[0];
    const game = { exe: "/path/to/GAME.EXE" } as Parameters<
      typeof profileMatchesGame
    >[1];
    expect(profileMatchesGame(profile, game)).toBe(true);
  });

  it("returns false when gameExe is empty", () => {
    const profile = { gameExe: null } as Parameters<
      typeof profileMatchesGame
    >[0];
    const game = { exe: "/path/to/GAME.EXE" } as Parameters<
      typeof profileMatchesGame
    >[1];
    expect(profileMatchesGame(profile, game)).toBe(false);
  });

  it("returns false when exe does not match", () => {
    const profile = { gameExe: "other.exe" } as Parameters<
      typeof profileMatchesGame
    >[0];
    const game = { exe: "/path/to/game.exe" } as Parameters<
      typeof profileMatchesGame
    >[1];
    expect(profileMatchesGame(profile, game)).toBe(false);
  });
});

describe("profileForGame", () => {
  it("prefers the active profile when several match", () => {
    const profiles = [makeProfile("a", "game.exe"), makeProfile("b", "GAME.EXE")];
    expect(profileForGame(profiles, "b", makeGame(1, "/x/game.exe"))?.id).toBe("b");
  });

  it("falls back to the first matching profile", () => {
    const profiles = [makeProfile("a", "game.exe"), makeProfile("b", "other.exe")];
    expect(profileForGame(profiles, "b", makeGame(1, "/x/game.exe"))?.id).toBe("a");
  });

  it("returns null when no profile is bound to the executable", () => {
    expect(
      profileForGame([makeProfile("a", "other.exe")], "a", makeGame(1, "/x/game.exe"))
    ).toBeNull();
    expect(profileForGame([makeProfile("a", null)], "a", makeGame(1, "/x/game.exe"))).toBeNull();
  });
});

describe("findProfileMatch", () => {
  it("prefers the active profile across running games", () => {
    const profiles = [makeProfile("a", "a.exe"), makeProfile("b", "b.exe")];
    const games = [makeGame(1, "/x/a.exe"), makeGame(2, "/x/b.exe")];
    expect(findProfileMatch(profiles, "b", games)).toEqual({
      game: games[1],
      profile: profiles[1],
    });
  });

  it("returns the first bound game when the active profile does not match", () => {
    const profiles = [makeProfile("a", "a.exe"), makeProfile("b", "other.exe")];
    const games = [makeGame(1, "/x/a.exe")];
    expect(findProfileMatch(profiles, "b", games)).toEqual({
      game: games[0],
      profile: profiles[0],
    });
  });

  it("returns null without a bound running game", () => {
    expect(
      findProfileMatch([makeProfile("a", "other.exe")], "a", [makeGame(1, "/x/game.exe")])
    ).toBeNull();
    expect(findProfileMatch([], null, [makeGame(1, "/x/game.exe")])).toBeNull();
  });
});

describe("cleanProfileName", () => {
  it("trims surrounding whitespace", () => {
    expect(cleanProfileName("  My Game  ")).toBe("My Game");
  });

  it("returns empty for an all-whitespace name", () => {
    expect(cleanProfileName("   ")).toBe("");
  });

  it("caps the name to the configured length", () => {
    expect(cleanProfileName("x".repeat(80))).toBe("x".repeat(48));
    expect(cleanProfileName("abcdef", 3)).toBe("abc");
  });
});

describe("shouldAutoAttachOnScan", () => {
  it("attaches when enabled and idle", () => {
    expect(shouldAutoAttachOnScan(true, "idle")).toBe(true);
    expect(shouldAutoAttachOnScan(true, "failed")).toBe(true);
  });

  it("never steals an active or attaching game", () => {
    expect(shouldAutoAttachOnScan(true, "active")).toBe(false);
    expect(shouldAutoAttachOnScan(true, "attaching")).toBe(false);
  });

  it("respects the disabled preference", () => {
    expect(shouldAutoAttachOnScan(false, "idle")).toBe(false);
  });
});

describe("shouldAutoAttachOnLaunch", () => {
  it("attaches a new matching game while idle or failed", () => {
    expect(shouldAutoAttachOnLaunch(true, "idle", true)).toBe(true);
    expect(shouldAutoAttachOnLaunch(true, "failed", true)).toBe(true);
  });

  it("never steals an active or attaching game", () => {
    expect(shouldAutoAttachOnLaunch(true, "active", true)).toBe(false);
    expect(shouldAutoAttachOnLaunch(true, "attaching", true)).toBe(false);
  });

  it("requires the preference and a bound match", () => {
    expect(shouldAutoAttachOnLaunch(false, "idle", true)).toBe(false);
    expect(shouldAutoAttachOnLaunch(true, "idle", false)).toBe(false);
  });
});

describe("liveOverlayEnabled", () => {
  it("uses the runtime value while a game is attached", () => {
    expect(liveOverlayEnabled("active", true, false)).toBe(true);
    expect(liveOverlayEnabled("active", false, true)).toBe(false);
  });

  it("uses the profile value when no game is attached", () => {
    expect(liveOverlayEnabled("idle", true, false)).toBe(false);
    expect(liveOverlayEnabled("failed", false, true)).toBe(true);
    expect(liveOverlayEnabled("attaching", true, false)).toBe(false);
  });
});

describe("shouldPollLiveStats", () => {
  it("polls only while a game is active and settings is visible", () => {
    expect(shouldPollLiveStats("active", "settings")).toBe(true);
  });

  it("does not poll on other views", () => {
    expect(shouldPollLiveStats("active", "dashboard")).toBe(false);
    expect(shouldPollLiveStats("active", "upscaling")).toBe(false);
  });

  it("does not poll when no game is attached", () => {
    expect(shouldPollLiveStats("idle", "settings")).toBe(false);
    expect(shouldPollLiveStats("failed", "settings")).toBe(false);
  });
});

describe("shouldSyncOverlayProfile", () => {
  it("syncs when a game is active and the values differ", () => {
    expect(shouldSyncOverlayProfile("active", true, false)).toBe(true);
    expect(shouldSyncOverlayProfile("active", false, true)).toBe(true);
  });

  it("does not sync when the values already match", () => {
    expect(shouldSyncOverlayProfile("active", true, true)).toBe(false);
    expect(shouldSyncOverlayProfile("active", false, false)).toBe(false);
  });

  it("does not overwrite the profile when no game is attached", () => {
    expect(shouldSyncOverlayProfile("idle", true, false)).toBe(false);
    expect(shouldSyncOverlayProfile("failed", true, false)).toBe(false);
    expect(shouldSyncOverlayProfile("attaching", false, true)).toBe(false);
  });
});
