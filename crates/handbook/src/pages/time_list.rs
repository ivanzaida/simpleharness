use std::sync::Arc;

use jiff::civil::Time;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::signals::set;
use simpleharness_ui::time_list::{TimeList, Times, time_list};

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("time_list", "Choosing a time", draw);

const fn time(hour: i8, minute: i8) -> Time {
  Time::constant(hour, minute, 0, 0)
}

const ANY: Times = Times {
  chosen: time(9, 0),
  first_to_come: Some(time(0, 0)),
  odd_minute: None,
};

const TODAY: Times = Times {
  chosen: time(14, 25),
  first_to_come: Some(time(14, 21)),
  odd_minute: None,
};

const ODD: Times = Times {
  chosen: time(9, 7),
  odd_minute: Some(7),
  ..ANY
};

const OVER: Times = Times {
  chosen: time(23, 55),
  first_to_come: None,
  odd_minute: None,
};

fn draw(ctx: &mut Ctx) -> Element {
  let mut opens = |id, times| ctx.mount_keyed::<Opens>(id, Begins { id, times });
  let shown = component("time_list::time_list")
    .state("Hours, and minutes five apart", opens("time-any", ANY))
    .state("What is over cannot be chosen", opens("time-today", TODAY))
    .state("With a minute that is in no list", opens("time-odd", ODD))
    .state("When all of the day is over", opens("time-over", OVER));
  all([shown])
}

#[derive(Clone, Copy, PartialEq)]
struct Begins {
  id: &'static str,
  times: Times,
}

struct Opens {
  list: TimeList,
  chosen: Signal<Time>,
  on_choose: Arc<dyn Fn(Time) + Send + Sync>,
}

impl Component for Opens {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let chosen = ctx.signal(ctx.props::<Begins>().times.chosen);
    let on_choose = {
      let chosen: Signal<Time> = chosen.clone();
      Arc::new(move |time| set(&chosen, time))
    };
    Self {
      list: TimeList::new(ctx),
      chosen,
      on_choose,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Begins { id, times } = *ctx.props::<Begins>();
    let chosen = self.chosen.get();
    let button = menu_button(&chosen.strftime("%-H:%M").to_string()).id(id);
    let list = time_list(
      &self.list,
      &format!("{id}-list"),
      Times { chosen, ..times },
      &self.on_choose,
    );
    Column::new()
      .child(self.list.handle().on(button).mount(ctx))
      .child(list)
  }
}
