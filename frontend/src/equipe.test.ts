import { describe, expect, it } from "vitest";
import { empresaInicial } from "./pages/Equipe";

describe("novo acesso de cliente", () => {
  const lista = [{ id: 1 }, { id: 2 }];
  it("vem com a empresa aberta, nunca com a primeira da lista", () => {
    expect(empresaInicial(lista, 2)).toBe(2);
    expect(empresaInicial(lista, null)).toBeNull();
    expect(empresaInicial(lista, undefined)).toBeNull();
    expect(empresaInicial(lista, 9)).toBeNull();
  });
});
