import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { CertificadoCliente, NotasGoverno as Estado } from "./api";
import { NotasGoverno, situacaoCertificado } from "./components/NotasGoverno";

const cert: CertificadoCliente = {
  titular: "PADARIA FICTICIA LTDA", documento: "90000001000138", valido_ate: "2027-06-30", uf: "SP",
  enviado_em: "2026-12-01 12:00:00", dias_para_vencer: 200, vence_logo: false, vencido: false,
};
const servico = (s: "nfe" | "nfse", erro: string | null = null) => ({
  servico: s, nome: s === "nfe" ? "NF-e (SEFAZ)" : "NFS-e (Ambiente Nacional)", ultimo_nsu: "000000000000042",
  ultima_busca: "2026-12-01 12:00:00", proxima_busca: "2026-12-02 12:00:00", nao_antes_de: null, notas_total: 37, notas_ultima: 5, resumos_total: 0, ultimo_erro: erro,
});
let estado: Estado | null = null;
vi.mock("./hooks", () => ({ useAssincrono: () => ({ dados: estado, erro: null, carregando: false, recarregar: () => {} }) }));

const tela = () => renderToStaticMarkup(<NotasGoverno clienteId={1} />);

describe("notas direto do governo", () => {
  it("sem certificado: pede o envio e não oferece busca", () => {
    estado = { certificado: null, servicos: [servico("nfe"), servico("nfse")], resumos_pendentes: 0 };
    expect(tela()).toContain("Enviar certificado");
    expect(tela()).not.toContain("Buscar agora");
  });
  it("com certificado: titular, CNPJ, estado de cada serviço e erro em português", () => {
    estado = { certificado: cert, servicos: [servico("nfe"), servico("nfse", "o Ambiente Nacional da NFS-e recusou: Certificado sem vínculo")], resumos_pendentes: 2 };
    const t = tela();
    expect(t).toContain("PADARIA FICTICIA LTDA");
    expect(t).toContain("90.000.001/0001-38");
    expect(t).toContain("Buscar agora");
    expect(t).toContain(">42<");
    expect(t).toContain("Certificado sem vínculo");
    expect(t).toContain("2 notas de compra chegaram");
    expect(t).not.toContain("PRIVATE");
  });
  it("vencimento: aviso em 30 dias e vencido", () => {
    expect(situacaoCertificado({ ...cert, dias_para_vencer: 12, vence_logo: true })).toEqual({ tom: "atencao", texto: "Vence em 12 dias" });
    expect(situacaoCertificado({ ...cert, dias_para_vencer: -1, vencido: true })).toEqual({ tom: "critico", texto: "Venceu em 30/06/2027" });
    expect(situacaoCertificado(cert).tom).toBe("bom");
    estado = { certificado: { ...cert, dias_para_vencer: 12, vence_logo: true }, servicos: [], resumos_pendentes: 0 };
    expect(tela()).toContain("certificado novo antes de vencer");
  });
});
