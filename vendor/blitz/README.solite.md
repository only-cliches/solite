# Blitz in Solite

The vendored crates come from [DioxusLabs/blitz at aa50a7d](https://github.com/DioxusLabs/blitz/tree/aa50a7d7428e76d9c952575ff85b6744ef308427)
(0.3.0-beta.8). This workspace contains the complete upstream sources of
`blitz-dom`, `blitz-paint`, `blitz-traits`, `debug_timer`, `parley_web`,
and `stylo_taffy`. The workspace manifest lists the crates Solite builds.

Keep Solite's input button styles and focus visibility behavior in Solite's
document setup and navigation runtime. The upstream tree already contains the
previous patches for pointer hit testing and coordinates, window chrome,
background sizing, paint ordering, inline layout, style cloning and snapshots,
sequential style traversal, and editor scroll positioning.
