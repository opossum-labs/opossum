use opm_macros_lib::EnsureValidated;
use opossum_core::generic_validators::{AllNotEmpty, AllPositive, Validated, ValidatedVec};

#[derive(EnsureValidated)]
struct Address {
    street: Validated<String, AllNotEmpty>,
    city: Validated<String, AllNotEmpty>,
}

#[derive(EnsureValidated)]
enum Contact {
    Email(Validated<String, AllNotEmpty>),
    Phone(Validated<String, AllNotEmpty>),

    // Unit variant, automatically ignored.
    Unknown,

    // Explicitly skipped variant.
    #[validate(skip)]
    Temporary,
}

#[derive(EnsureValidated)]
struct User {
    name: Validated<String, AllNotEmpty>,
    address: Address, // Nested type with its own EnsureValidated
    contact: Contact, // Nested type
    misc_data: ValidatedVec<i32, AllPositive, AllNotEmpty>, // Custom validated vector

    #[validate(skip)]
    cached_value: Option<String>, // Skipped from validation
}

fn main() {}
