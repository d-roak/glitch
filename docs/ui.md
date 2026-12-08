# Lab viewer UI

The Rust viewer uses the neutral dark tokens and New York component anatomy from [shadcn/ui](https://ui.shadcn.com/docs/theming) ([MIT license](https://github.com/shadcn-ui/ui/blob/main/LICENSE.md)). The inline navigation icons are from [Lucide](https://lucide.dev/) ([license](https://github.com/lucide-icons/lucide/blob/main/LICENSE)).

The port uses hand-written HTML and CSS for Sidebar, Table, Badge, Progress, Button, Input, Select (native), Alert, Card and Separator. It uses system fonts and renders dark only. Layout and navigation use neutral grays. Charts and named status badges use semantic accents. Progress always uses a white fill on a neutral track.

The viewer renders its markup, styles and icons without external assets. Demo interactions run locally in the page.
