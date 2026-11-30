pub const ISO_CODES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT", "BGN", "BHD", "BIF",
    "BMD", "BND", "BOB", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD", "CAD", "CDF", "CHF", "CLP", "CNY", "COP", "CRC",
    "CUP", "CVE", "CZK", "DJF", "DKK", "DOP", "DZD", "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GHS",
    "GIP", "GMD", "GNF", "GTQ", "GYD", "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR", "IQD", "IRR", "ISK", "JMD",
    "JOD", "JPY", "KES", "KGS", "KHR", "KMF", "KRW", "KWD", "KYD", "KZT", "LAK", "LBP", "LKR", "LRD", "LSL", "LYD",
    "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP", "MRU", "MUR", "MVR", "MWK", "MXN", "MYR", "MZN", "NAD", "NGN",
    "NIO", "NOK", "NPR", "NZD", "OMR", "PAB", "PEN", "PGK", "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB",
    "RWF", "SAR", "SBD", "SCR", "SDG", "SEK", "SGD", "SHP", "SLE", "SOS", "SRD", "SSP", "STN", "SYP", "SZL", "THB",
    "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH", "UGX", "USD", "UYU", "UZS", "VES", "VND", "VUV",
    "WST", "XAF", "XCD", "XOF", "XPF", "YER", "ZAR", "ZMW",
];

// Lowercase codes that are also ordinary words or units ("all", "cup", "top", "mad", "gel", "bob", "pen", "try")
// only count as currencies when written in uppercase.
const LOWERCASE_CODES: &[&str] = &[
    "usd", "eur", "brl", "gbp", "jpy", "cny", "inr", "krw", "rub", "chf", "mxn", "ils", "thb", "pln", "zar", "aed",
    "sar", "myr", "idr", "vnd", "ngn", "uah", "sek", "nok", "dkk", "cad", "aud", "nzd", "hkd", "sgd", "ars", "clp",
    "cop", "czk", "huf", "ron", "bgn", "isk", "php", "twd", "egp", "kes", "uyu", "pyg", "kzt", "qar", "kwd",
];

const ALIASES: &[(&str, &str)] = &[
    ("$", "USD"), ("us$", "USD"), ("dollar", "USD"), ("dollars", "USD"), ("buck", "USD"), ("bucks", "USD"),
    ("€", "EUR"), ("euro", "EUR"), ("euros", "EUR"),
    ("r$", "BRL"), ("real", "BRL"), ("reais", "BRL"), ("reals", "BRL"),
    ("£", "GBP"), ("quid", "GBP"),
    ("¥", "JPY"), ("yen", "JPY"),
    ("yuan", "CNY"), ("rmb", "CNY"), ("renminbi", "CNY"),
    ("₹", "INR"), ("rupee", "INR"), ("rupees", "INR"),
    ("₩", "KRW"), ("won", "KRW"),
    ("₽", "RUB"), ("ruble", "RUB"), ("rubles", "RUB"), ("rouble", "RUB"), ("roubles", "RUB"),
    ("franc", "CHF"), ("francs", "CHF"),
    ("peso", "MXN"), ("pesos", "MXN"), ("mx$", "MXN"),
    ("₪", "ILS"), ("shekel", "ILS"), ("shekels", "ILS"),
    ("฿", "THB"), ("baht", "THB"),
    ("₺", "TRY"), ("lira", "TRY"),
    ("zł", "PLN"), ("zloty", "PLN"),
    ("rand", "ZAR"),
    ("dirham", "AED"), ("dirhams", "AED"),
    ("riyal", "SAR"), ("riyals", "SAR"),
    ("ringgit", "MYR"),
    ("rupiah", "IDR"),
    ("₫", "VND"), ("dong", "VND"),
    ("₦", "NGN"), ("naira", "NGN"),
    ("₴", "UAH"), ("hryvnia", "UAH"),
    ("krona", "SEK"), ("kronor", "SEK"),
    ("krone", "NOK"), ("kroner", "NOK"),
    ("c$", "CAD"), ("ca$", "CAD"),
    ("a$", "AUD"), ("au$", "AUD"),
    ("nz$", "NZD"), ("hk$", "HKD"), ("s$", "SGD"),
];

pub const POUND_WORDS: &[&str] = &["pound", "pounds", "quid"];

pub fn code_for(token: &str) -> Option<&'static str> {
    if token.len() == 3 && token.chars().all(|c| c.is_ascii_uppercase()) {
        return ISO_CODES.iter().copied().find(|code| *code == token);
    }
    let lower = token.to_lowercase();
    if let Some(code) = LOWERCASE_CODES.iter().find(|code| **code == lower) {
        return ISO_CODES.iter().copied().find(|iso| iso.eq_ignore_ascii_case(code));
    }
    ALIASES.iter().find(|(alias, _)| *alias == lower).map(|(_, code)| *code)
}

pub fn name(code: &str) -> &'static str {
    match code {
        "USD" => "US Dollar",
        "EUR" => "Euro",
        "BRL" => "Brazilian Real",
        "GBP" => "British Pound",
        "JPY" => "Japanese Yen",
        "CNY" => "Chinese Yuan",
        "INR" => "Indian Rupee",
        "KRW" => "South Korean Won",
        "RUB" => "Russian Ruble",
        "CHF" => "Swiss Franc",
        "MXN" => "Mexican Peso",
        "ILS" => "Israeli Shekel",
        "THB" => "Thai Baht",
        "TRY" => "Turkish Lira",
        "PLN" => "Polish Złoty",
        "ZAR" => "South African Rand",
        "AED" => "UAE Dirham",
        "SAR" => "Saudi Riyal",
        "MYR" => "Malaysian Ringgit",
        "IDR" => "Indonesian Rupiah",
        "VND" => "Vietnamese Dong",
        "NGN" => "Nigerian Naira",
        "UAH" => "Ukrainian Hryvnia",
        "SEK" => "Swedish Krona",
        "NOK" => "Norwegian Krone",
        "DKK" => "Danish Krone",
        "CAD" => "Canadian Dollar",
        "AUD" => "Australian Dollar",
        "NZD" => "New Zealand Dollar",
        "HKD" => "Hong Kong Dollar",
        "SGD" => "Singapore Dollar",
        "ARS" => "Argentine Peso",
        "CLP" => "Chilean Peso",
        "COP" => "Colombian Peso",
        "UYU" => "Uruguayan Peso",
        "PYG" => "Paraguayan Guaraní",
        "PEN" => "Peruvian Sol",
        "CZK" => "Czech Koruna",
        "HUF" => "Hungarian Forint",
        "RON" => "Romanian Leu",
        "ISK" => "Icelandic Króna",
        "PHP" => "Philippine Peso",
        "TWD" => "New Taiwan Dollar",
        "EGP" => "Egyptian Pound",
        _ => "",
    }
}

pub fn decimals(code: &str) -> usize {
    match code {
        "JPY" | "KRW" | "VND" | "CLP" | "PYG" | "ISK" | "IDR" | "HUF" => 0,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_aliases_resolve() {
        assert_eq!(code_for("USD"), Some("USD"));
        assert_eq!(code_for("brl"), Some("BRL"));
        assert_eq!(code_for("Reais"), Some("BRL"));
        assert_eq!(code_for("R$"), Some("BRL"));
        assert_eq!(code_for("€"), Some("EUR"));
        assert_eq!(code_for("TOP"), Some("TOP"));
    }

    #[test]
    fn lowercase_words_that_are_units_stay_units() {
        assert_eq!(code_for("cup"), None);
        assert_eq!(code_for("all"), None);
        assert_eq!(code_for("top"), None);
        assert_eq!(code_for("pound"), None);
    }
}
