//! Lossless storage for the low component of double-single wire points.

#[derive(Clone, Debug)]
pub struct PointResiduals(Storage);

#[derive(Clone, Debug)]
enum Storage {
    Xyz(Vec<[f32; 3]>),
    Xy(Box<[[f32; 2]]>),
    Zero(u32),
    UniformDot([f32; 3]),
    SharedXy {
        values: std::sync::Arc<Vec<[f32; 2]>>,
        range: std::ops::Range<u32>,
    },
    SharedXyz {
        values: std::sync::Arc<Vec<[f32; 3]>>,
        range: std::ops::Range<u32>,
    },
}

impl Default for PointResiduals {
    fn default() -> Self {
        Self(Storage::Xyz(Vec::new()))
    }
}

impl From<Vec<[f32; 3]>> for PointResiduals {
    fn from(values: Vec<[f32; 3]>) -> Self {
        Self(Storage::Xyz(values))
    }
}

#[derive(Clone, Copy)]
pub enum ResidualView<'a> {
    Xyz(&'a [[f32; 3]]),
    Xy(&'a [[f32; 2]]),
    Zero(usize),
    UniformDot([f32; 3]),
}

impl ResidualView<'_> {
    /// The residual of an index below the length.
    #[inline]
    fn at(self, index: usize) -> [f32; 3] {
        match self {
            Self::Xyz(values) => values[index],
            Self::Xy(values) => [values[index][0], values[index][1], 0.0],
            Self::Zero(_) => [0.0; 3],
            Self::UniformDot(v) => if index == 2 { [0.0; 3] } else { v },
        }
    }

    #[inline]
    pub fn get(self, index: usize) -> Option<[f32; 3]> {
        match self {
            Self::Xyz(values) => values.get(index).copied(),
            Self::Xy(values) => values.get(index).map(|&[x, y]| [x, y, 0.0]),
            Self::Zero(len) => (index < len).then_some([0.0; 3]),
            Self::UniformDot(v) => match index {
                0 | 1 | 3 | 4 => Some(v),
                2 => Some([0.0; 3]),
                _ => None,
            },
        }
    }
}

impl PointResiduals {
    /// Whether both hold the same residuals for `len` points, bit for bit.
    pub fn same_bits(&self, other: &Self, len: usize) -> bool {
        let (ours, theirs) = (self.view(), other.view());
        (0..len).all(|index| {
            ours.get(index).map(|value| value.map(f32::to_bits))
                == theirs.get(index).map(|value| value.map(f32::to_bits))
        })
    }

    /// Inline storage for a 5-point `RenderObject::Dot` residual (`[v, v, 0, v, v]`).
    #[inline]
    pub fn uniform_dot(residual: [f32; 3]) -> Self {
        if residual.iter().all(|c| c.to_bits() == 0) {
            Self(Storage::Zero(5))
        } else {
            Self(Storage::UniformDot(residual))
        }
    }

    #[inline]
    pub fn view(&self) -> ResidualView<'_> {
        match &self.0 {
            Storage::Xyz(values) => ResidualView::Xyz(values),
            Storage::Xy(values) => ResidualView::Xy(values),
            Storage::Zero(len) => ResidualView::Zero(*len as usize),
            Storage::UniformDot(v) => ResidualView::UniformDot(*v),
            Storage::SharedXy { values, range } => {
                ResidualView::Xy(&values[range.start as usize..range.end as usize])
            }
            Storage::SharedXyz { values, range } => {
                ResidualView::Xyz(&values[range.start as usize..range.end as usize])
            }
        }
    }

    #[inline]
    pub fn get(&self, index: usize) -> Option<[f32; 3]> {
        self.view().get(index)
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Storage::Xyz(values) => values.len(),
            Storage::Xy(values) => values.len(),
            Storage::Zero(len) => *len as usize,
            Storage::UniformDot(_) => 5,
            Storage::SharedXy { range, .. } | Storage::SharedXyz { range, .. } => {
                (range.end - range.start) as usize
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn allocated_bytes(&self) -> usize {
        match &self.0 {
            Storage::Xyz(values) => values.capacity() * std::mem::size_of::<[f32; 3]>(),
            Storage::Xy(values) => std::mem::size_of_val(values.as_ref()),
            Storage::Zero(_) | Storage::UniformDot(_) => 0,
            Storage::SharedXy { range, .. } => {
                (range.end - range.start) as usize * std::mem::size_of::<[f32; 2]>()
            }
            Storage::SharedXyz { range, .. } => {
                (range.end - range.start) as usize * std::mem::size_of::<[f32; 3]>()
            }
        }
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = [f32; 3]> + '_ {
        let view = self.view();
        (0..self.len()).map(move |i| view.at(i))
    }

    pub fn clear(&mut self) {
        match &mut self.0 {
            Storage::Xyz(values) => values.clear(),
            Storage::Xy(_)
            | Storage::Zero(_)
            | Storage::UniformDot(_)
            | Storage::SharedXy { .. }
            | Storage::SharedXyz { .. } => *self = Self::default(),
        }
    }

    pub fn dense_mut(&mut self) -> &mut Vec<[f32; 3]> {
        let expanded = match &self.0 {
            Storage::Xyz(_) => None,
            Storage::Xy(values) => Some(values.iter().map(|&[x, y]| [x, y, 0.0]).collect()),
            Storage::Zero(len) => Some(vec![[0.0; 3]; *len as usize]),
            Storage::UniformDot(v) => Some(vec![*v, *v, [0.0; 3], *v, *v]),
            Storage::SharedXy { values, range } => Some(
                values[range.start as usize..range.end as usize]
                    .iter()
                    .map(|&[x, y]| [x, y, 0.0])
                    .collect(),
            ),
            Storage::SharedXyz { values, range } => {
                Some(values[range.start as usize..range.end as usize].to_vec())
            }
        };
        if let Some(dense) = expanded {
            self.0 = Storage::Xyz(dense);
        }
        let Storage::Xyz(values) = &mut self.0 else {
            unreachable!()
        };
        values
    }

    pub fn into_dense(self) -> Vec<[f32; 3]> {
        match self.0 {
            Storage::Xyz(values) => values,
            Storage::Xy(values) => values.iter().map(|&[x, y]| [x, y, 0.0]).collect(),
            Storage::Zero(len) => vec![[0.0; 3]; len as usize],
            Storage::UniformDot(v) => vec![v, v, [0.0; 3], v, v],
            Storage::SharedXy { values, range } => values[range.start as usize..range.end as usize]
                .iter()
                .map(|&[x, y]| [x, y, 0.0])
                .collect(),
            Storage::SharedXyz { values, range } => {
                values[range.start as usize..range.end as usize].to_vec()
            }
        }
    }

    pub fn compact_planar(&mut self) {
        if let Storage::Xyz(values) = &self.0 {
            // A negative zero or any nonzero residual must survive bit for bit.
            if values.is_empty() {
                return;
            }
            if let Ok(len) = u32::try_from(values.len()) {
                if values.iter().all(|p| p.iter().all(|c| c.to_bits() == 0)) {
                    self.0 = Storage::Zero(len);
                    return;
                }
            }
            if values.len() == 5
                && values[2].iter().all(|c| c.to_bits() == 0)
                && {
                    let v0 = values[0].map(f32::to_bits);
                    [1, 3, 4]
                        .into_iter()
                        .all(|i| values[i].map(f32::to_bits) == v0)
                }
            {
                self.0 = Storage::UniformDot(values[0]);
                return;
            }
            if values.iter().all(|p| p[2].to_bits() == 0) {
                self.0 = Storage::Xy(values.iter().map(|&[x, y, _]| [x, y]).collect());
            }
        }
    }

    /// Pool small `Xy` and `Xyz` residuals across a batch into shared slabs.
    pub(crate) fn pack_batch(residuals: &mut [&mut Self]) {
        let mut xy_len = 0usize;
        let mut xy_count = 0usize;
        let mut xyz_len = 0usize;
        let mut xyz_count = 0usize;
        for r in residuals.iter() {
            match &r.0 {
                Storage::Xy(values) if (2..=32).contains(&values.len()) => {
                    xy_len += values.len();
                    xy_count += 1;
                }
                Storage::Xyz(values) if (2..=32).contains(&values.len()) => {
                    xyz_len += values.len();
                    xyz_count += 1;
                }
                _ => {}
            }
        }
        if xy_count >= 2 {
            let mut packed = Vec::with_capacity(xy_len);
            for r in residuals.iter() {
                if let Storage::Xy(values) = &r.0 {
                    if (2..=32).contains(&values.len()) {
                        packed.extend_from_slice(values);
                    }
                }
            }
            let packed = std::sync::Arc::new(packed);
            let mut start = 0u32;
            for r in residuals.iter_mut() {
                let len = match &r.0 {
                    Storage::Xy(values) if (2..=32).contains(&values.len()) => values.len() as u32,
                    _ => continue,
                };
                let end = start + len;
                r.0 = Storage::SharedXy {
                    values: std::sync::Arc::clone(&packed),
                    range: start..end,
                };
                start = end;
            }
        }
        if xyz_count >= 2 {
            let mut packed = Vec::with_capacity(xyz_len);
            for r in residuals.iter() {
                if let Storage::Xyz(values) = &r.0 {
                    if (2..=32).contains(&values.len()) {
                        packed.extend_from_slice(values);
                    }
                }
            }
            let packed = std::sync::Arc::new(packed);
            let mut start = 0u32;
            for r in residuals.iter_mut() {
                let len = match &r.0 {
                    Storage::Xyz(values) if (2..=32).contains(&values.len()) => values.len() as u32,
                    _ => continue,
                };
                let end = start + len;
                r.0 = Storage::SharedXyz {
                    values: std::sync::Arc::clone(&packed),
                    range: start..end,
                };
                start = end;
            }
        }
    }

    pub fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        match &self.0 {
            Storage::Xyz(values) => {
                0u8.hash(h);
                bytemuck::cast_slice::<_, u8>(values).hash(h);
            }
            Storage::SharedXyz { values, range } => {
                0u8.hash(h);
                bytemuck::cast_slice::<_, u8>(&values[range.start as usize..range.end as usize])
                    .hash(h);
            }
            Storage::Xy(values) => {
                1u8.hash(h);
                bytemuck::cast_slice::<_, u8>(values).hash(h);
            }
            Storage::SharedXy { values, range } => {
                1u8.hash(h);
                bytemuck::cast_slice::<_, u8>(&values[range.start as usize..range.end as usize])
                    .hash(h);
            }
            Storage::Zero(len) => {
                2u8.hash(h);
                len.hash(h);
            }
            Storage::UniformDot(v) => {
                3u8.hash(h);
                v.map(f32::to_bits).hash(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_residuals_stays_24_bytes() {
        assert_eq!(std::mem::size_of::<PointResiduals>(), 24);
    }

    #[test]
    fn planar_storage_preserves_bits_and_expands_for_mutation() {
        let points = vec![[0.01234, -0.025, 0.0], [-0.0, f32::NAN, 0.0]];
        let mut packed = PointResiduals::from(points.clone());
        let dense_bytes = packed.allocated_bytes();
        packed.compact_planar();
        assert!(matches!(packed.0, Storage::Xy(_)));
        assert!(packed.allocated_bytes() < dense_bytes);
        for (i, point) in points.iter().enumerate() {
            assert_eq!(
                packed.get(i).unwrap().map(f32::to_bits),
                point.map(f32::to_bits)
            );
        }
        let mut edited = packed.clone();
        edited.dense_mut()[0][2] = 0.25;
        assert_eq!(packed.get(0).unwrap()[2], 0.0);
        assert_eq!(edited.get(0).unwrap()[2], 0.25);
    }

    #[test]
    fn signed_zero_and_nonzero_z_stay_in_full_storage() {
        for z in [-0.0_f32, f32::from_bits(1), 0.125] {
            let mut residuals = PointResiduals::from(vec![[1.0, 2.0, z]]);
            residuals.compact_planar();
            assert!(matches!(residuals.0, Storage::Xyz(_)));
            assert_eq!(residuals.get(0).unwrap()[2].to_bits(), z.to_bits());
        }
    }

    #[test]
    fn zero_and_uniform_dot_compact_without_heap_and_preserve_bits() {
        let mut zeros = PointResiduals::from(vec![[0.0; 3]; 4]);
        zeros.compact_planar();
        assert!(matches!(zeros.0, Storage::Zero(4)));
        assert_eq!(zeros.allocated_bytes(), 0);
        assert_eq!(zeros.len(), 4);
        assert_eq!(zeros.get(3), Some([0.0; 3]));
        assert_eq!(zeros.get(4), None);

        let mut neg_zero = PointResiduals::from(vec![[-0.0, 0.0, 0.0], [0.0; 3]]);
        neg_zero.compact_planar();
        assert!(matches!(neg_zero.0, Storage::Xy(_)));
        assert_eq!(neg_zero.get(0).unwrap()[0].to_bits(), (-0.0_f32).to_bits());

        let v = [0.0125_f32, -0.025_f32, 0.0_f32];
        let mut dot = PointResiduals::from(vec![v, v, [0.0; 3], v, v]);
        dot.compact_planar();
        assert!(matches!(dot.0, Storage::UniformDot(_)));
        assert_eq!(dot.allocated_bytes(), 0);
        assert_eq!(dot.len(), 5);
        assert_eq!(dot.get(0), Some(v));
        assert_eq!(dot.get(2), Some([0.0; 3]));
        assert_eq!(dot.get(4), Some(v));
        assert_eq!(dot.get(5), None);

        let direct = PointResiduals::uniform_dot(v);
        assert_eq!(direct.allocated_bytes(), 0);
        assert_eq!(direct.clone().into_dense(), vec![v, v, [0.0; 3], v, v]);

        let zero_dot = PointResiduals::uniform_dot([0.0; 3]);
        assert!(matches!(zero_dot.0, Storage::Zero(5)));
    }

    #[test]
    fn pack_batch_pools_xy_and_xyz_and_detaches_on_edit() {
        let mut a = PointResiduals::from(vec![[0.1, 0.2, 0.0], [0.3, 0.4, 0.0]]);
        a.compact_planar();
        let mut b = PointResiduals::from(vec![[0.5, 0.6, 0.0], [0.7, 0.8, 0.0]]);
        b.compact_planar();
        let mut c = PointResiduals::from(vec![[0.1, 0.2, 0.3], [0.4, 0.5, 0.6]]);
        let mut d = PointResiduals::from(vec![[0.7, 0.8, 0.9], [1.0, 1.1, 1.2]]);

        PointResiduals::pack_batch(&mut [&mut a, &mut b, &mut c, &mut d]);
        assert!(matches!(a.0, Storage::SharedXy { .. }));
        assert!(matches!(b.0, Storage::SharedXy { .. }));
        assert!(matches!(c.0, Storage::SharedXyz { .. }));
        assert!(matches!(d.0, Storage::SharedXyz { .. }));

        a.dense_mut()[0][0] = 9.0;
        assert_eq!(a.get(0).unwrap()[0], 9.0);
        assert_eq!(b.get(0).unwrap()[0], 0.5);

        c.dense_mut()[1][2] = 8.0;
        assert_eq!(c.get(1).unwrap()[2], 8.0);
        assert_eq!(d.get(1).unwrap()[2], 1.2);
    }
}
