//! Self-contained product deployment entry. It accepts only current-format state.

#[path = "../product_bridge.rs"]
mod product_bridge;

fn main() -> anyhow::Result<()> {
    product_bridge::run()
}
