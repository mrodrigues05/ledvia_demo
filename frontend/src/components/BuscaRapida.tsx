import { useEffect, useRef } from "react";
import { Command } from "cmdk";
import { Building2, CornerDownLeft, Search } from "lucide-react";
import type { Grupo } from "./navegacao";
import { useEstado } from "../estado";

/** Atalho global: Ctrl+K (⌘K no Mac) abre e fecha a busca rápida. */
export function useAtalhoBusca(alternar: () => void) {
  const ref = useRef(alternar);
  ref.current = alternar;
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() === "k" && (e.ctrlKey || e.metaKey) && !e.altKey) {
        e.preventDefault();
        ref.current();
      }
    };
    addEventListener("keydown", f);
    return () => removeEventListener("keydown", f);
  }, []);
}

/** Botão da casca que abre a busca rápida. */
export function BotaoBusca({ aoAbrir }: { aoAbrir: () => void }) {
  return (
    <button type="button" className="busca-botao" onClick={aoAbrir} aria-keyshortcuts="Control+K" aria-label="Abrir cliente ou tela (Ctrl+K)">
      <Search size={15} strokeWidth={1.75} aria-hidden className="icone" />
      <span>Abrir cliente</span>
      <kbd className="tecla">Ctrl K</kbd>
    </button>
  );
}

const semAcento = (t: string) => t.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
/** Acha pelo trecho do nome, sem acento (a busca solta do cmdk trazia nomes que só tinham as letras espalhadas). */
const filtrar = (valor: string, busca: string, chaves?: string[]) => (semAcento([valor, ...(chaves ?? [])].join(" ")).includes(semAcento(busca.trim())) ? 1 : 0);

/** Busca rápida: abre um cliente pelo nome ou vai para uma tela principal. Esc fecha. */
export function BuscaRapida({ telas, aoAbrirCliente, aoIrPara, aoFechar }: { telas: Grupo[]; aoAbrirCliente: (id: number) => void; aoIrPara: (para: string) => void; aoFechar: () => void }) {
  const { clientes } = useEstado();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (d && !d.open) d.showModal();
    d?.querySelector("input")?.focus();
    return () => d?.close();
  }, []);
  const itens = telas.flatMap((g) => g.telas.map((t) => ({ para: t.para, rotulo: g.telas.length > 1 ? `${g.rotulo} · ${t.rotulo}` : g.rotulo })));
  return (
    <dialog
      ref={ref}
      className="modal busca-rapida"
      aria-label="Busca rápida"
      onCancel={(e) => {
        e.preventDefault();
        aoFechar();
      }}
      onClick={(e) => e.target === ref.current && aoFechar()}
    >
      <Command label="Abrir cliente ou tela" loop filter={filtrar}>
        <div className="busca-rapida-campo">
          <Search size={16} strokeWidth={1.75} aria-hidden className="icone" />
          <Command.Input autoFocus placeholder="Abrir cliente ou tela…" />
          <kbd className="tecla">Esc</kbd>
        </div>
        <Command.List className="busca-rapida-lista">
          <Command.Empty className="busca-rapida-vazio">Nada com esse nome.</Command.Empty>
          {clientes.length > 0 && (
            <Command.Group heading="Clientes">
              {clientes.map((c) => (
                <Command.Item key={c.id} value={`${c.nome} #${c.id}`} keywords={[c.nome]} onSelect={() => aoAbrirCliente(c.id)}>
                  <Building2 size={15} strokeWidth={1.75} aria-hidden className="icone" />
                  <span>{c.nome}</span>
                  <CornerDownLeft size={14} strokeWidth={1.75} aria-hidden className="icone busca-rapida-enter" />
                </Command.Item>
              ))}
            </Command.Group>
          )}
          <Command.Group heading="Telas">
            {itens.map((t) => (
              <Command.Item key={t.para} value={`${t.rotulo} ${t.para}`} keywords={[t.rotulo]} onSelect={() => aoIrPara(t.para)}>
                <span>{t.rotulo}</span>
                <CornerDownLeft size={14} strokeWidth={1.75} aria-hidden className="icone busca-rapida-enter" />
              </Command.Item>
            ))}
          </Command.Group>
        </Command.List>
      </Command>
    </dialog>
  );
}
