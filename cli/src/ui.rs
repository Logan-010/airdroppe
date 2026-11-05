use airdroppe_core::Node;
use ratatui::DefaultTerminal;
use std::io;

fn ui(_node: &Node, term: &mut DefaultTerminal) -> io::Result<()> {
    term.draw(|f| f.render_widget("TODO", f.area()))?;

    Ok(())
}

pub fn run(node: &Node) -> color_eyre::Result<()> {
    ratatui::run(|term| {
        ui(node, term)?;

        io::Result::Ok(())
    })?;

    Ok(())
}
