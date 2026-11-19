//! Embed versioned definitions at build time. Insertion copies source text,
//! so saved projects can run without consulting the template catalog.

use crate::Project;
use anyhow::{Result, bail};

impl Project {
    /// Append a selected definition to the project document for authoring.
    /// The caller can validate the resulting model through the shared runtime.
    ///
    /// # Parameters
    /// - `self`: Editable project whose original source stays in authored order.
    /// - `id`: Exact versioned identifier printed in the inserted source.
    ///
    /// # Returns
    /// Success after appending the definition in a separate top-level block.
    ///
    /// # Errors
    /// Reports an unknown identifier before changing the source.
    pub fn insert_template(&mut self, id: &str) -> Result<()> {
        // Each ID selects fixed bytes embedded in the binary for offline use.
        let definition = match id {
            "spherical-cell-v1" => include_str!("../../../library/cells/spherical-cell.soma"),
            "tumor-v1" => include_str!("../../../library/cells/tumor.soma"),
            "bacterium-v1" => include_str!("../../../library/cells/bacterium.soma"),
            "oxygen-response-v1" => {
                include_str!("../../../library/cells/oxygen-sensitive-cell.soma")
            }
            _ => bail!(
                "unknown project template {id:?}; use spherical-cell-v1, tumor-v1, bacterium-v1, or oxygen-response-v1"
            ),
        };
        // Finish the preceding line even when the authored document omitted its final newline.
        self.model.push_str("\n\n");
        // Preserve the version comment and editable literal values in the model itself.
        self.model.push_str(definition);
        Ok(())
    }
}
