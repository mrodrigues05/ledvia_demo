// A marca do escritório (nome e logo) que sai no relatório do cliente.
import { api } from "./api";
import { useAssincrono } from "./hooks";

/** Os mesmos limites do servidor (`dados/src/marca.rs`), que é quem confere de verdade. */
export const LOGO_MAX_KB = 500;

/** Motivo para nem enviar o arquivo; `null` = pode enviar. */
export function recusaDoLogo(arquivo: { type: string; size: number }): string | null {
  if (arquivo.type !== "image/png" && arquivo.type !== "image/jpeg") return "Escolha uma imagem em PNG ou JPEG. SVG e outros formatos não são aceitos.";
  if (arquivo.size > LOGO_MAX_KB * 1024) return `O logo tem ${Math.ceil(arquivo.size / 1024)} KB e o limite é ${LOGO_MAX_KB} KB. Reduza a imagem e tente de novo.`;
  return null;
}

/** Nome e logo já baixados, para imprimir. Enquanto carrega, ou se falhar, vale o nome do cadastro. */
export function useMarca(nomeDoCadastro: string) {
  const m = useAssincrono(async () => {
    const marca = await api.marca();
    return { nome: marca.nome, logo: marca.logo ? await api.logoMarca() : null };
  }, []);
  return { nome: m.dados?.nome ?? nomeDoCadastro, logo: m.dados?.logo ?? null, carregando: m.carregando, falhou: m.erro !== null };
}
