## Counts for text, folders and tables. Keep $count numeric.

count-lines =
    { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
count-spans =
    { $count ->
        [one] { $count } changed span
       *[other] { $count } changed spans
    }
count-additions =
    { $count ->
        [one] { $count } addition
       *[other] { $count } additions
    }
count-removals =
    { $count ->
        [one] { $count } removal
       *[other] { $count } removals
    }
count-changes =
    { $count ->
        [one] { $count } change
       *[other] { $count } changes
    }
count-hidden =
    { $count ->
        [one] { $count } line hidden
       *[other] { $count } lines hidden
    }
count-unimportant =
    { $count ->
        [one] { $count } unimportant line
       *[other] { $count } unimportant lines
    }
count-entries =
    { $count ->
        [one] { $count } entry
       *[other] { $count } entries
    }
count-unverified =
    { $count ->
        [one] { $count } unverified entry
       *[other] { $count } unverified entries
    }
count-rows =
    { $count ->
        [one] { $count } changed row
       *[other] { $count } changed rows
    }
count-columns =
    { $count ->
        [one] { $count } changed column
       *[other] { $count } changed columns
    }
count-ambiguous =
    { $count ->
        [one] { $count } ambiguous row
       *[other] { $count } ambiguous rows
    }
