use opossum_core::{
    error::OpmResult,
    opm_document::{OpmDocument, optimization::ParameterAddress},
};

pub struct ParameterApplier;

impl ParameterApplier {
    /// Applies a scalar value to the specified target address in the document.
    ///
    /// # Errors
    ///
    /// This function returns an error if the underlying properties or node attributes could not be set.
    pub fn set_value(
        doc: &mut OpmDocument,
        address: &ParameterAddress,
        value: f64,
    ) -> OpmResult<()> {
        doc.set_parameter_value(address, value)
    }

    /// Rebuilds all optical surfaces across the model after parameters have been updated.
    ///
    /// # Errors
    ///
    /// This function returns an error if the underlying node surfaces of the model could not be created.
    pub fn finalize_update(doc: &mut OpmDocument) -> OpmResult<()> {
        doc.finalize_parameter_update()
    }
}
