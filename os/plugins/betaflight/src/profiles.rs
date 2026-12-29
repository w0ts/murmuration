//! What is known of each profile. There are four at most: a list says it with a tenth of the code of the library's map.

#[derive(Clone, Debug, PartialEq)]
pub struct Profiles<T>(Vec<(u8, T)>);

impl<T> Default for Profiles<T> {
    fn default() -> Self {
        Profiles(vec![])
    }
}

impl<T: Clone> Profiles<T> {
    /// Only this one, or none.
    pub fn one(profile: u8, value: Option<T>) -> Self {
        Profiles(value.map(|v| (profile, v)).into_iter().collect())
    }

    pub fn get(&self, profile: u8) -> Option<&T> {
        let (_, value) = self.0.iter().find(|(p, _)| *p == profile)?;
        Some(value)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, (u8, T)> {
        self.0.iter()
    }

    /// With this one, in its place: they stay in their order.
    pub fn with(&self, profile: u8, value: T) -> Self {
        let mut all = self.0.clone();
        match all.iter().position(|(p, _)| *p >= profile) {
            Some(at) if all[at].0 == profile => all[at].1 = value,
            Some(at) => all.insert(at, (profile, value)),
            None => all.push((profile, value)),
        }
        Profiles(all)
    }

    /// With everything that `newer` knows.
    pub fn with_all(&self, newer: &Self) -> Self {
        let all = newer.0.iter();
        all.fold(self.clone(), |all, (p, v)| all.with(*p, v.clone()))
    }

    pub fn only(&self, stays: impl Fn(u8, &T) -> bool) -> Self {
        let all = self.0.iter().filter(|(p, v)| stays(*p, v));
        Profiles(all.cloned().collect())
    }
}

#[cfg(test)]
impl<T: Clone, const N: usize> From<[(u8, T); N]> for Profiles<T> {
    fn from(all: [(u8, T); N]) -> Self {
        all.into_iter()
            .fold(Profiles::default(), |known, (p, v)| known.with(p, v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_is_there_once_and_in_order() {
        let all = Profiles::from([(2, 'c'), (0, 'a'), (3, 'd'), (2, 'x')]);
        assert_eq!(all.0, [(0, 'a'), (2, 'x'), (3, 'd')]);
        assert_eq!((all.get(2), all.get(1)), (Some(&'x'), None));
        let newer = Profiles::from([(1, 'b'), (3, 'y')]);
        let both = all.with_all(&newer);
        assert_eq!(both.0, [(0, 'a'), (1, 'b'), (2, 'x'), (3, 'y')]);
        assert_eq!(both.only(|p, v| p > 0 && *v != 'x').0, newer.0);
        assert_eq!(Profiles::one(4, Some('e')).0, [(4, 'e')]);
        assert_eq!(Profiles::<char>::one(4, None), Profiles::default());
    }
}
