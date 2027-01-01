//! Notes on what an agent said.
use karas_core::review::passage::PieceKind;

use super::*;
use crate::content::chat_selection::{painted_keys, selected_ends};
use crate::content::markdown::{answer_of, text_number};

/// One of everything an answer can have.
const ANSWER: &str = r#"# The plan

Stop the **old** server with `stop`, then move the data.

![a picture](missing.png) and words, and ![far](https://a.dev/x.png)

- One
  - Two, *nested*

    ```sh
    bake --loaves 12
    ```
- [ ] Three

> Quoted words.
>
> | In | a quote |
> |---|---|
> | x | y |

> [!NOTE]
> Without a title.

> [!WARNING] Hot
> With one.

| Step | Time |
|---|---|
| Move | |
| Start | 1 min |

$$
a^2 + b^2
$$

```mermaid
flowchart LR
  A --> B
```

```openui
root = Card("Hi", [Text("There")])
```

```openui
root = Card(
```

```ts
connect(url, {
  retries: 0,
});
```

---

The end of it."#;

fn answered(core: &FakeCore) {
    let address = core.add_session("omp", "bakery");
    core.reply(&address, ANSWER);
}

fn answer_id(t: &mut E2e) -> String {
    use karas_core::transcript::ChatItemKind;
    t.app(|app, _| {
        let is_it = |item: &&karas_core::transcript::ChatItem| matches!(item.kind, ChatItemKind::Assistant { .. });
        app.feed.snapshot.items.iter().find(is_it).unwrap().id.clone()
    })
}

#[test]
fn the_texts_of_an_answer_are_numbered_as_they_are_drawn() {
    e2e(answered, |t| {
        t.until_text("The end of it.");
        t.run(900);
        let (id, theme) = (answer_id(t), t.app(|app, _| app.theme));
        let cwd = t.app(|app, _| app.active_pane().unwrap().cwd.clone());
        let answer = answer_of(ANSWER, &cwd, theme);
        assert!(std::sync::Arc::ptr_eq(&answer, &answer_of(ANSWER, &cwd, theme)), "it was made anew");
        let drawn: Vec<_> = painted_keys()
            .into_iter()
            .filter_map(|(key, text)| Some((text_number(&key, &id)?, text)))
            .collect();
        t.shot("everything");
        assert!(drawn.len() > 20, "{drawn:#?}");
        for (number, text) in &drawn {
            let piece = &answer.pieces()[*number];
            // Neither a picture that can't be shown nor what stands for a title is said by the answer.
            let is_ours = piece.text.is_empty() && (text.contains("can't be shown") || text == "Note");
            assert!(is_ours || piece.text.trim_end() == text.trim_end(), "{number}: {text:?} isn't {piece:?}");
        }
        let all = drawn.iter().map(|(number, _)| *number).collect::<std::collections::HashSet<_>>();
        for (number, piece) in answer.pieces().iter().enumerate() {
            assert!(piece.text.is_empty() || all.contains(&number), "{number} isn't drawn: {piece:?}");
        }
        let cells = answer.pieces().iter().filter(|piece| matches!(piece.kind, PieceKind::Cell { table: 1, .. }));
        assert_eq!(cells.count(), 5);

        // What is selected is known by these numbers.
        let text = t.text_bounds("The end of it.");
        t.drag(point(text.left() + px(1.0), text.center().y), point(text.right() - px(1.0), text.center().y));
        let [(first, from), (last, to)] = selected_ends().unwrap();
        let place = |key: &str, at| (text_number(key, &id).unwrap(), at);
        let passage = answer.pick(place(&first, from), place(&last, to)).unwrap();
        assert!("The end of it.".contains(&passage.text) && passage.text.len() > 8, "{passage:?}");
    });
}
