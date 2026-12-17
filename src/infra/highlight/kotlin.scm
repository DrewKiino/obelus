[
  "abstract" "actual" "annotation" "as" "by" "catch" "class" "companion" "const" "constructor"
  "crossinline" "data" "do" "else" "enum" "expect" "external" "final" "finally" "for" "fun"
  "if" "import" "in" "infix" "init" "inline" "inner" "interface" "internal" "is" "lateinit"
  "noinline" "object" "open" "operator" "out" "override" "package" "private" "protected" "public"
  "return" "sealed" "super" "suspend" "tailrec" "this" "throw" "try" "typealias" "val" "value"
  "var" "vararg" "when" "where" "while"
] @keyword

[(line_comment) (block_comment)] @comment
[(string_literal) (multiline_string_literal) (character_literal)] @string
[(number_literal) (float_literal)] @number
(annotation) @attribute
(user_type (identifier) @type)
