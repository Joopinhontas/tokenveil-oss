import { expect, it } from "vitest";
import { getOptional, setTransport } from "../src/lib/api/client";

function server(routes: Record<string, unknown>) {
  const asked: string[] = [];
  setTransport((path) => {
    asked.push(path);
    return Promise.resolve(
      path in routes ? new Response(JSON.stringify(routes[path])) : new Response('{"detail":"Not Found"}', { status: 404 }),
    );
  });
  return asked;
}

it("uses what the server offers, and hides the rest", async () => {
  server({ "/api/auth/methods": { password: true, oidc: null }, "/api/activity": [] });
  expect(await getOptional("/api/auth/methods")).toEqual({ password: true, oidc: null });
  expect(await getOptional("/api/activity")).toEqual([]);
  expect(await getOptional("/api/projects")).toBeNull();
});

it("reports a broken server instead of hiding the feature", async () => {
  setTransport(() =>
    Promise.resolve(new Response("{}", { status: 500 })),
  );
  await expect(getOptional("/api/activity")).rejects.toMatchObject({ status: 500 });
});
