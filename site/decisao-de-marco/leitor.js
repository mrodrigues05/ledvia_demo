// Worker de leitura: descompacta e lê um lote de notas fora da linha principal,
// para a página continuar respondendo com dezenas de milhares de arquivos.
import { lerLote } from "./notas.js";

self.onmessage = async ({ data }) => {
  const r = await lerLote(data.itens, (feitos) => self.postMessage({ id: data.id, feitos }));
  self.postMessage({ id: data.id, feitos: data.itens.length, r });
};
