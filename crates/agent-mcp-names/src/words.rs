//! Fixed vocabulary tests: the lists are Bridge's, unchanged.

use std::collections::HashSet;

use super::{ADJECTIVES, NOUNS};

/// Bridge's lists, verbatim from `framing/names.rs` (the origin of the copies in
/// Run and Pool). Any edit to the library lists fails here.
const BRIDGE_ADJECTIVES: &str = "\
Amber Azure Alpine Analog Arctic Astral Auburn Autumn Avid Balsam
Baltic Beaded Blooming Blue Bold Boreal Breezy Bright Brisk Bronze
Brown Brushed Calm Celadon Centered Cherry Chilled Chiming Circular Classic
Clear Coastal Cobalt Compact Cool Copper Coral Cosmic Crisp Curved
Dappled Deep Delicate Dewy Digital Distant Dry Dusky Early Earthy
Eastern Edged Elastic Emerald Even Faint Fine Floral Flowing Foggy
Folded Fractal Fresh Frosted Frozen Fuzzy Gentle Gilded Glassy Glossy
Golden Grassy Green Guided Hazel Hazy Hidden Icy Inner Ivory
Jade Keen Khaki Kind Laced Leafy Level Light Lilac Linear
Lively Local Lofty Long Lunar Lush Lustrous Marble Marine Matte
Mellow Misty Modest Mosaic Mossy Muted Narrow Near Neat Nimble
Noble Northern Ochre Olive Onyx Opal Open Orange Orchid Outer
Pacific Pale Pastel Peach Pearly Pebbled Pink Plain Placid Plum
Plush Polished Quiet Rapid Remote Rich Ridged Rippled Rocky Rolling
Rosy Round Ruby Rusty Sandy Satin Scarlet Shaded Shiny Silky
Silver Simple Slate Sleek Slim Smooth Snowy Soft Solar Solid
Southern Spherical Spotted Spring Starlit Steady Steel Stellar Still Striped
Subtle Summer Sunny Swift Tawny Teal Tender Thin Tidal Tinted
Topaz Traced Trim Umber Velvet Vivid Warm Wavy Western White
Wild Willow Windy Winter Wispy Woven Yellow Young Zesty";

/// Bridge's noun list, verbatim.
const BRIDGE_NOUNS: &str = "\
Acorn Alder Alpaca Anchor Apricot Arbor Arch Aspen Aster Avocet
Badger Barn Basin Bay Beacon Bee Beech Bell Bison Bloom
Boulder Bramble Branch Breeze Brook Buffalo Cabin Cairn Canary Candle
Canoe Canyon Carp Cat Cave Chime Circle Cliff Cloud Clover
Coast Comet Cone Cove Crane Creek Crest Cricket Crocus Cube
Cypress Dahlia Daisy Deer Delta Dew Dome Dove Drum Dune
Eagle Echo Elm Falcon Fennel Finch Fir Fjord Flame Flute
Foal Fog Fox Frond Frost Gable Gale Garden Gate Gazelle
Geode Glade Globe Grove Gull Harbor Hare Harp Hawk Heron
Hill Hive Holly Horizon Iris Isle Ivy Jay Juniper Kestrel
Kite Knoll Lagoon Lake Larch Lark Laurel Leaf Lens Lichen
Lily Llama Magpie Maple Marsh Meadow Mesa Minnow Moon Moss
Moth Nest Newt Oak Oat Osprey Otter Owl Palm Panda
Park Path Pearl Pebble Petal Pine Plover Pond Poppy Porch
Prism Quail Quartz Quill Rabbit Rain Raven Reed Reef Ridge
Robin Rock Root Rowan Sail Sand Seal Seed Shade Shell
Shore Shrub Siskin Skiff Sky Slope Snow Sparrow Sprig Sprout
Stag Star Stem Stilt Stoat Stone Stork Stream Summit Swan
Swift Tern Thyme Tide Trout Tulip Vale Vetch Vine Vista
Wave Web Wheat Wing Wren Yak Yew Zebra Zinnia";

/// Both lists are Bridge's: 199 words each, same order, unique and short labels.
#[test]
fn word_lists_match_bridge() {
    for (words, bridge) in [(ADJECTIVES, BRIDGE_ADJECTIVES), (NOUNS, BRIDGE_NOUNS)] {
        let words: Vec<_> = words.split_ascii_whitespace().collect();
        let bridge: Vec<_> = bridge.split_ascii_whitespace().collect();
        assert_eq!(words.len(), 199);
        assert_eq!(words, bridge, "word list differs from Bridge");
        assert_eq!(words.iter().copied().collect::<HashSet<_>>().len(), words.len());
        for word in words {
            assert!(word.len() <= 10);
            assert!(word.bytes().all(|b| b.is_ascii_alphabetic()));
        }
    }
}
