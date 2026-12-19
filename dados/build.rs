// Recompila quando muda uma migração (o sqlx::migrate! embute os arquivos).
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
