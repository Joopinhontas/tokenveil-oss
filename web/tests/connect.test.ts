import { expect, test } from "vitest";
import { connectCommand, isProtected } from "../src/lib/util/connect";

test("one command for each system", () => {
  const origin = "https://veil.example.com";
  expect(connectCommand("connect", "codex", "unix", origin).command).toBe(
    "curl -fsSL https://veil.example.com/connect/codex.sh | sh",
  );
  expect(connectCommand("disconnect", "claude-code", "windows", origin).command).toBe(
    "irm https://veil.example.com/disconnect/claude-code.ps1 | iex",
  );
});

test("no command where the key would travel in clear", () => {
  expect(isProtected({ protocol: "https:", hostname: "veil.example.com" })).toBe(true);
  expect(isProtected({ protocol: "http:", hostname: "localhost" })).toBe(true);
  expect(isProtected({ protocol: "http:", hostname: "veil.example.com" })).toBe(false);
});
