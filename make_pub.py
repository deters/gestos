import os
import re

directory = "src/bin/gestos"

for root, _, files in os.walk(directory):
    for f in files:
        if f.endswith(".rs") and f != "main.rs":
            filepath = os.path.join(root, f)
            with open(filepath, "r") as file:
                content = file.read()
            
            # Make functions public
            content = re.sub(r'^fn ', 'pub fn ', content, flags=re.MULTILINE)
            # Make `async fn` public
            content = re.sub(r'^async fn ', 'pub async fn ', content, flags=re.MULTILINE)
            
            with open(filepath, "w") as file:
                file.write(content)
