import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api, consultaVersaoPedidos } from "./api";
import { vigiar } from "./hooks";

const ouvintes = () => ({ addEventListener: vi.fn(), removeEventListener: vi.fn() });

describe("atualizar sozinho", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("window", ouvintes());
    vi.stubGlobal("document", { ...ouvintes(), visibilityState: "visible" });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("consulta a cada 30 s e só recarrega quando a marca muda", async () => {
    const marcas = ["a", "a", "b", "b"];
    const consulta = vi.fn(() => Promise.resolve(marcas.shift() ?? "b"));
    const aoMudar = vi.fn();
    const parar = vigiar(consulta, aoMudar, 30_000);
    await vi.advanceTimersByTimeAsync(0);
    expect(consulta).toHaveBeenCalledTimes(1); // a primeira leitura só guarda a marca
    await vi.advanceTimersByTimeAsync(29_999);
    expect(consulta).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(consulta).toHaveBeenCalledTimes(2);
    expect(aoMudar).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(consulta).toHaveBeenCalledTimes(3);
    expect(aoMudar).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(aoMudar).toHaveBeenCalledTimes(1);
    parar();
    await vi.advanceTimersByTimeAsync(90_000);
    expect(consulta).toHaveBeenCalledTimes(4);
  });

  it("com a aba escondida, não consulta", async () => {
    vi.stubGlobal("document", { ...ouvintes(), visibilityState: "hidden" });
    const consulta = vi.fn(() => Promise.resolve("a"));
    const parar = vigiar(consulta, () => {}, 30_000);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(consulta).not.toHaveBeenCalled();
    parar();
  });

  it("o cliente não chama /pedidos/versao; o escritório chama", async () => {
    const versao = vi.spyOn(api, "versaoPedidos").mockResolvedValue("v1");
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    expect(consultaVersaoPedidos(7, true)).toBeNull();
    expect(versao).not.toHaveBeenCalled();
    expect(fetch).not.toHaveBeenCalled();
    const doEscritorio = consultaVersaoPedidos(7, false);
    expect(doEscritorio).not.toBeNull();
    await expect(doEscritorio!()).resolves.toBe("v1");
    expect(versao).toHaveBeenCalledWith(7);
  });
});
