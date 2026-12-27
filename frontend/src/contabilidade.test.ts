import { expect, it } from "vitest";
import { semAprovacao } from "./pages/Contabilidade";

it("conta os meses do período que ainda não foram aprovados", () => {
  expect(semAprovacao("2026-11", "2026-11", [])).toBe(1);
  expect(semAprovacao("2026-11", "2026-11", ["2026-11"])).toBe(0);
  expect(semAprovacao("2025-11", "2026-02", ["2025-12", "2026-05"])).toBe(3);
});
