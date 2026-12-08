//! Built-in sources (spec §3.1), one module per site.

pub mod cvbankas;
pub mod cvlt;
pub mod cvmarket;
pub mod cvonline;
pub mod himalayas;
pub mod jobicy;
pub mod linkedin;
pub mod remoteok;
pub mod wwr;

use crate::source::Source;
use jf_core::config::{Config, Site};

/// The built-in source for a site, set up from the config.
pub fn source(site: Site, cfg: &Config) -> Box<dyn Source> {
    match site {
        Site::Linkedin => Box::new(linkedin::Linkedin::lt(
            &cfg.linkedin_location,
            cfg.linkedin_combine_keywords,
        )),
        Site::LinkedinEu => Box::new(linkedin::Linkedin::eu(
            &cfg.linkedin_eu_location,
            cfg.linkedin_combine_keywords,
        )),
        Site::Cvbankas => Box::new(cvbankas::Cvbankas),
        Site::Cvonline => Box::new(cvonline::Cvonline),
        Site::Cvmarket => Box::new(cvmarket::Cvmarket),
        Site::Cvlt => Box::new(cvlt::Cvlt),
        Site::Jobicy => Box::new(jobicy::Jobicy),
        Site::Himalayas => Box::new(himalayas::Himalayas),
        Site::Remoteok => Box::new(remoteok::RemoteOk),
        Site::Wwr => Box::new(wwr::Wwr {
            feeds: cfg.wwr_feeds.clone(),
        }),
    }
}

/// All ten built-in sources in the default order; the scan picks the
/// enabled ones of the selected regions.
pub fn built_in(cfg: &Config) -> Vec<Box<dyn Source>> {
    Site::ALL.iter().map(|s| source(*s, cfg)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jf_core::config::Region;

    #[test]
    fn every_site_has_its_source() {
        let cfg = Config::default();
        let all = built_in(&cfg);
        assert_eq!(all.len(), Site::ALL.len());
        for (src, site) in all.iter().zip(Site::ALL) {
            assert_eq!(src.key(), site.key());
            let eu = matches!(
                site,
                Site::LinkedinEu | Site::Jobicy | Site::Himalayas | Site::Remoteok | Site::Wwr
            );
            let want = if eu { Region::Eu } else { Region::Lt };
            assert_eq!(src.region(), want, "{}", site.key());
        }
    }
}
