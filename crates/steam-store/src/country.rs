use std::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreCountry {
    pub code: &'static str,
    pub name: &'static str,
    pub currency: &'static str,
}

pub const STORE_COUNTRIES: &[StoreCountry] = &[
    StoreCountry { code: "AR", name: "Argentina", currency: "ARS" },
    StoreCountry { code: "AU", name: "Australia", currency: "AUD" },
    StoreCountry { code: "AT", name: "Austria", currency: "EUR" },
    StoreCountry { code: "BE", name: "Belgium", currency: "EUR" },
    StoreCountry { code: "BR", name: "Brazil", currency: "BRL" },
    StoreCountry { code: "BG", name: "Bulgaria", currency: "BGN" },
    StoreCountry { code: "CA", name: "Canada", currency: "CAD" },
    StoreCountry { code: "CL", name: "Chile", currency: "CLP" },
    StoreCountry { code: "CN", name: "China", currency: "CNY" },
    StoreCountry { code: "CO", name: "Colombia", currency: "COP" },
    StoreCountry { code: "CR", name: "Costa Rica", currency: "CRC" },
    StoreCountry { code: "HR", name: "Croatia", currency: "EUR" },
    StoreCountry { code: "CZ", name: "Czechia", currency: "CZK" },
    StoreCountry { code: "DK", name: "Denmark", currency: "DKK" },
    StoreCountry { code: "EE", name: "Estonia", currency: "EUR" },
    StoreCountry { code: "FI", name: "Finland", currency: "EUR" },
    StoreCountry { code: "FR", name: "France", currency: "EUR" },
    StoreCountry { code: "DE", name: "Germany", currency: "EUR" },
    StoreCountry { code: "GR", name: "Greece", currency: "EUR" },
    StoreCountry { code: "HK", name: "Hong Kong", currency: "HKD" },
    StoreCountry { code: "IN", name: "India", currency: "INR" },
    StoreCountry { code: "ID", name: "Indonesia", currency: "IDR" },
    StoreCountry { code: "IE", name: "Ireland", currency: "EUR" },
    StoreCountry { code: "IL", name: "Israel", currency: "ILS" },
    StoreCountry { code: "IT", name: "Italy", currency: "EUR" },
    StoreCountry { code: "JP", name: "Japan", currency: "JPY" },
    StoreCountry { code: "KZ", name: "Kazakhstan", currency: "KZT" },
    StoreCountry { code: "LV", name: "Latvia", currency: "EUR" },
    StoreCountry { code: "LT", name: "Lithuania", currency: "EUR" },
    StoreCountry { code: "LU", name: "Luxembourg", currency: "EUR" },
    StoreCountry { code: "MY", name: "Malaysia", currency: "MYR" },
    StoreCountry { code: "MX", name: "Mexico", currency: "MXN" },
    StoreCountry { code: "NL", name: "Netherlands", currency: "EUR" },
    StoreCountry { code: "NZ", name: "New Zealand", currency: "NZD" },
    StoreCountry { code: "NO", name: "Norway", currency: "NOK" },
    StoreCountry { code: "PA", name: "Panama", currency: "USD" },
    StoreCountry { code: "PE", name: "Peru", currency: "PEN" },
    StoreCountry { code: "PH", name: "Philippines", currency: "PHP" },
    StoreCountry { code: "PL", name: "Poland", currency: "PLN" },
    StoreCountry { code: "PT", name: "Portugal", currency: "EUR" },
    StoreCountry { code: "RO", name: "Romania", currency: "RON" },
    StoreCountry { code: "SA", name: "Saudi Arabia", currency: "SAR" },
    StoreCountry { code: "SG", name: "Singapore", currency: "SGD" },
    StoreCountry { code: "SK", name: "Slovakia", currency: "EUR" },
    StoreCountry { code: "SI", name: "Slovenia", currency: "EUR" },
    StoreCountry { code: "ZA", name: "South Africa", currency: "ZAR" },
    StoreCountry { code: "KR", name: "South Korea", currency: "KRW" },
    StoreCountry { code: "ES", name: "Spain", currency: "EUR" },
    StoreCountry { code: "SE", name: "Sweden", currency: "SEK" },
    StoreCountry { code: "CH", name: "Switzerland", currency: "CHF" },
    StoreCountry { code: "TW", name: "Taiwan", currency: "TWD" },
    StoreCountry { code: "TH", name: "Thailand", currency: "THB" },
    StoreCountry { code: "TR", name: "Turkey", currency: "TRY" },
    StoreCountry { code: "UA", name: "Ukraine", currency: "UAH" },
    StoreCountry { code: "AE", name: "United Arab Emirates", currency: "AED" },
    StoreCountry { code: "GB", name: "United Kingdom", currency: "GBP" },
    StoreCountry { code: "US", name: "United States", currency: "USD" },
    StoreCountry { code: "UY", name: "Uruguay", currency: "UYU" },
    StoreCountry { code: "VN", name: "Vietnam", currency: "VND" },
];

static ACTIVE_COUNTRY: RwLock<&'static str> = RwLock::new("BE");

pub fn default_country() -> &'static str {
    "BE"
}

pub fn store_countries() -> &'static [StoreCountry] {
    STORE_COUNTRIES
}

pub fn find_country(code: &str) -> Option<&'static StoreCountry> {
    let upper = code.trim().to_ascii_uppercase();
    STORE_COUNTRIES.iter().find(|country| country.code == upper)
}

pub fn normalize_country(code: &str) -> Option<&'static str> {
    find_country(code).map(|country| country.code)
}

pub fn set_country(code: &str) -> Option<&'static str> {
    let normalized = normalize_country(code)?;
    match ACTIVE_COUNTRY.write() {
        Ok(mut guard) => *guard = normalized,
        Err(poisoned) => *poisoned.into_inner() = normalized,
    }
    Some(normalized)
}

pub fn country() -> &'static str {
    match ACTIVE_COUNTRY.read() {
        Ok(guard) => *guard,
        Err(poisoned) => *poisoned.into_inner(),
    }
}

pub fn currency_of(code: &str) -> &'static str {
    find_country(code).map(|country| country.currency).unwrap_or("EUR")
}

pub fn currency() -> &'static str {
    currency_of(country())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_match_their_currency() {
        assert_eq!(normalize_country("be"), Some("BE"));
        assert_eq!(normalize_country(" US "), Some("US"));
        assert_eq!(normalize_country("XX"), None);
        assert_eq!(currency_of("BE"), "EUR");
        assert_eq!(currency_of("US"), "USD");
        assert_eq!(currency_of("KR"), "KRW");
        assert_eq!(currency_of("unknown"), "EUR");
        assert!(store_countries().iter().any(|country| country.code == default_country()));
    }
}
