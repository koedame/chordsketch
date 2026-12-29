#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    pub wanted_x: i32,
    pub width: f32,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Fit {
    pub xs: Vec<i32>,
    pub scale: f32,
}

const GAP: i32 = 4;

pub(crate) fn fit(items: &[Item], left: i32, right: i32, scale: f32) -> Fit {
    let count = i32::try_from(items.len()).unwrap_or(i32::MAX).max(1);
    let room = (right - left).max(0);
    let gap = GAP.min(room / count.saturating_mul(2));
    let ink_room = (room - gap * (count - 1) - count).max(0) as f32;
    let natural: f32 = items.iter().map(|item| item.width).sum();
    let scale = if natural * scale > ink_room {
        (ink_room / natural * 100.0).floor().max(1.0) / 100.0
    } else {
        scale
    };
    let widths: Vec<i32> = items
        .iter()
        .map(|item| (item.width * scale).ceil() as i32)
        .collect();

    let mut xs: Vec<i32> = Vec::with_capacity(items.len());
    let mut min_x = left;
    for (item, width) in items.iter().zip(&widths) {
        let x = item.wanted_x.max(min_x);
        xs.push(x);
        min_x = x + width + gap;
    }
    let mut max_end = right;
    for (x, width) in xs.iter_mut().zip(&widths).rev() {
        *x = (*x).min(max_end - width).max(left);
        max_end = *x - gap;
    }
    Fit { xs, scale }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Fonts {
    Viewer,
    #[cfg(any(test, feature = "png", feature = "pdf"))]
    Bundled,
}

pub(crate) fn width_attr(fonts: Fonts, width: f32) -> String {
    match fonts {
        Fonts::Viewer => {
            format!(" textLength=\"{width:.1}\" lengthAdjust=\"spacingAndGlyphs\"")
        }
        #[cfg(any(test, feature = "png", feature = "pdf"))]
        Fonts::Bundled => String::new(),
    }
}

pub(crate) fn narrow_attr(x: i32, scale: f32) -> String {
    if scale < 1.0 {
        format!(
            " transform=\"translate({x} 0) scale({scale} 1) translate({neg_x} 0)\"",
            neg_x = -x,
        )
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fit, Item, fit};

    fn item(wanted_x: i32, width: f32) -> Item {
        Item { wanted_x, width }
    }

    #[test]
    fn items_that_do_not_touch_stay_where_they_want_to_be() {
        let placed = fit(&[item(10, 20.0), item(70, 20.0)], 10, 110, 1.0);
        assert_eq!(
            placed,
            Fit {
                xs: vec![10, 70],
                scale: 1.0
            }
        );
    }

    #[test]
    fn an_item_that_would_cover_its_neighbour_pushes_it_along() {
        let placed = fit(&[item(10, 50.0), item(40, 30.0)], 10, 110, 1.0);
        assert_eq!(placed.xs, vec![10, 64]);
        assert_eq!(placed.scale, 1.0);
    }

    #[test]
    fn an_item_that_would_leave_the_run_is_pulled_back_with_its_neighbours() {
        let placed = fit(&[item(50, 30.0), item(90, 40.0)], 10, 110, 1.0);
        assert_eq!(placed.xs, vec![36, 70]);
    }

    #[test]
    fn items_wider_than_the_run_are_narrowed_until_they_fit() {
        let items = [item(10, 90.0), item(60, 90.0)];
        let placed = fit(&items, 10, 110, 1.0);
        assert!(placed.scale < 0.6, "{placed:?}");
        let first_end = placed.xs[0] + (90.0 * placed.scale).ceil() as i32;
        assert!(first_end < placed.xs[1], "{placed:?}");
        assert!(placed.xs[1] + (90.0 * placed.scale).ceil() as i32 <= 110);
    }
}
