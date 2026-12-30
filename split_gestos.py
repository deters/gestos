import re

with open("src/bin/gestos/main.rs", "r") as f:
    content = f.read()

# We will define ranges for modules manually if needed, or just let python do basic string searches.
