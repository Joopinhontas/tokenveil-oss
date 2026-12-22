"""Provider-neutral view of a conversation, and the blocks a scripted reply is made of."""

from dataclasses import dataclass, field


@dataclass
class Text:
    text: str


@dataclass
class Thinking:
    text: str


@dataclass
class Call:
    """A tool call. `args` is a dict, or a string for a freeform (custom) tool."""

    name: str
    args: object
    namespace: str = ""


@dataclass
class Reply:
    blocks: list
    # Overrides the reported prompt size, to push a client into compaction.
    input_tokens: int = 0


@dataclass
class Conversation:
    prompt: str = ""
    # Outputs of the tool calls made since the last user prompt, one list per reply.
    results: list = field(default_factory=list)
    tools: list = field(default_factory=list)
    model: str = ""
    # Every text of the request, whatever its role.
    everything: str = ""

    @property
    def step(self):
        return len(self.results)

    @property
    def last(self):
        """Text of the most recent tool outputs."""
        return "\n".join(self.results[-1]) if self.results else ""
