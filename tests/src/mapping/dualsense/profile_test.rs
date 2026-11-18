use super::*;

impl Profile {
    pub(crate) fn parse_for_device(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        let profile: Self = serde_saphyr::from_str(content).map_err(io::Error::other)?;
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(in crate::mapping) fn to_yaml(&self) -> io::Result<String> {
        serde_saphyr::to_string(self).map_err(io::Error::other)
    }
}
