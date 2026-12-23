{ pkgs }:

let
  rev = "26a0f5ee9fafebf8524598194390d5510a51000c";
  files = {
    "dictionary00.txt" = { path = "dictionary_oss/dictionary00.txt"; hash = "sha256-A5sgpLQ4q3CTtaxM7xVtrAsUsakIXqqOLx+yK+fCXmk="; };
    "dictionary01.txt" = { path = "dictionary_oss/dictionary01.txt"; hash = "sha256-Ug7/YGHkxeNTyb4+XBoVBFBzz58Kkj3drEmprTJsEnE="; };
    "dictionary02.txt" = { path = "dictionary_oss/dictionary02.txt"; hash = "sha256-F5ck3mIl0hHMr/S5z/x3uzwO/bdBuASNcyzCH1cywvE="; };
    "dictionary03.txt" = { path = "dictionary_oss/dictionary03.txt"; hash = "sha256-zhfjsLzJnpP2K//84qkLlJy93RiIrjn47tXOHjnbiIY="; };
    "dictionary04.txt" = { path = "dictionary_oss/dictionary04.txt"; hash = "sha256-NE/96z5H2le9YfIF1Ex+YDoxM8ZQ775vsuvxuh0suF4="; };
    "dictionary05.txt" = { path = "dictionary_oss/dictionary05.txt"; hash = "sha256-mxn8WEbdfLmc6MBCtDIyIcYS/npK102udthwmz86GI8="; };
    "dictionary06.txt" = { path = "dictionary_oss/dictionary06.txt"; hash = "sha256-gf29HCxDvnHJ+ykAi+SBbytnB3oZw86TYMb3qbDemDs="; };
    "dictionary07.txt" = { path = "dictionary_oss/dictionary07.txt"; hash = "sha256-IjE/Hia/bHmuAeEJf2SmEAFAJeOuPeP/nwaHCE7H+DU="; };
    "dictionary08.txt" = { path = "dictionary_oss/dictionary08.txt"; hash = "sha256-Zbs/ePIdvgdZfb9ITNvzaj2KKHx+sC4yvbsFI2edIbs="; };
    "dictionary09.txt" = { path = "dictionary_oss/dictionary09.txt"; hash = "sha256-TemZUmByBAlTKUsrMm20oAZKLoliEyRvbrCWnK989c4="; };
    "connection_single_column.txt" = { path = "dictionary_oss/connection_single_column.txt"; hash = "sha256-B6pZRTIj7L/3Rzm1IZ2nv9xqNpGm+KE6VvwtTVCUMsU="; };
    "id.def" = { path = "dictionary_oss/id.def"; hash = "sha256-B6BaJow3g7fgKzbkqlkVVaLdGaHzyTiRV2dAdhwVTy0="; };
    "README.txt" = { path = "dictionary_oss/README.txt"; hash = "sha256-ax3ma8b6MOC0XcRbjI9sV714r/kjwmGj7/+sjrhve6w="; };
    "segmenter.def" = { path = "rules/segmenter.def"; hash = "sha256-+vFOyYehLjbHlrNbT4TiEMangPWuUr3cf4CszFiGGyE="; };
    "symbol.tsv" = { path = "symbol/symbol.tsv"; hash = "sha256-vGiwMqGV8gPcy6b5VmdCQZm6mxhf7ivmTuqpWSU8CXo="; };
    "emoji_data.tsv" = { path = "emoji/emoji_data.tsv"; hash = "sha256-zUaVZOHMTl7E3EA1zeOFaOhtpFKIScpzdMlr9igWBXI="; };
  };
  cldrTag = "release-48";
  cldrFiles = {
    "annotations-en.xml" = { path = "annotations/en.xml"; hash = "sha256-hRGq3QRv26Lw/+WQJmzti79IF1rRObJnXYXXFBBXsjU="; };
    "annotations-en-derived.xml" = { path = "annotationsDerived/en.xml"; hash = "sha256-12vQQcjJ57ALcWr/i32dv1CYdwEOGR1e/QaL4lU+Bm4="; };
  };
  fetch = base: pkgs.lib.mapAttrsToList (name: f: {
    inherit name;
    path = pkgs.fetchurl {
      url = "${base}/${f.path}";
      inherit (f) hash;
    };
  });
in
pkgs.linkFarm "mozc-data-${builtins.substring 0 7 rev}" (
  fetch "https://raw.githubusercontent.com/google/mozc/${rev}/src/data" files
  ++ fetch "https://raw.githubusercontent.com/unicode-org/cldr/${cldrTag}/common" cldrFiles
)
